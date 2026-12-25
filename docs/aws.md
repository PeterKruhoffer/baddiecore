# Host it on AWS

[Back to README](../README.md)

This runs Baddiecore on one virtual machine (EC2), with images and PDFs in S3. The machine reads and writes the files through its own role, so there is no access key to keep. MySQL runs on the same machine; the last part of this page moves it to RDS.

**These resources cost money** from the moment you create them. Check the [price calculator](https://calculator.aws) for one `t3.medium` machine, 30 GB of disk, a public address and S3 storage.

## Create the machine and the storage

Open [AWS CloudShell](https://console.aws.amazon.com/cloudshell) in the region you want to use. It works in the browser, also on Windows. Paste the steps in the same window, because later ones use names set by earlier ones.

1. Create a private bucket. Its name must be unique in all of AWS, so it ends in random characters.

   ```sh
   NAME=baddiecore-$(openssl rand -hex 4)
   aws s3 mb s3://$NAME
   ```

2. Create a role that may use this bucket, and let you open a terminal on the machine from the browser.

   ```sh
   aws iam create-role --role-name $NAME --assume-role-policy-document '{"Version":"2012-10-17",
     "Statement":[{"Effect":"Allow","Principal":{"Service":"ec2.amazonaws.com"},"Action":"sts:AssumeRole"}]}'
   aws iam put-role-policy --role-name $NAME --policy-name media --policy-document '{"Version":"2012-10-17",
     "Statement":[{"Effect":"Allow","Action":["s3:GetObject","s3:PutObject","s3:DeleteObject"],"Resource":"arn:aws:s3:::'$NAME'/*"},
     {"Effect":"Allow","Action":"s3:ListBucket","Resource":"arn:aws:s3:::'$NAME'"}]}'
   aws iam attach-role-policy --role-name $NAME --policy-arn arn:aws:iam::aws:policy/AmazonSSMManagedInstanceCore
   aws iam create-instance-profile --instance-profile-name $NAME
   aws iam add-role-to-instance-profile --instance-profile-name $NAME --role-name $NAME
   ```

3. Open the ports for HTTP and HTTPS.

   ```sh
   GROUP=$(aws ec2 create-security-group --group-name $NAME --description "Baddiecore" --query GroupId --output text)
   aws ec2 authorize-security-group-ingress --group-id $GROUP --protocol tcp --port 80 --cidr 0.0.0.0/0
   aws ec2 authorize-security-group-ingress --group-id $GROUP --protocol tcp --port 443 --cidr 0.0.0.0/0
   ```

4. Start a machine with Ubuntu. Keep `HttpPutResponseHopLimit=2`: with 1, a program inside Docker cannot use the machine's role.

   ```sh
   MACHINE=$(aws ec2 run-instances --instance-type t3.medium \
     --image-id resolve:ssm:/aws/service/canonical/ubuntu/server/24.04/stable/current/amd64/hvm/ebs-gp3/ami-id \
     --iam-instance-profile Name=$NAME --security-group-ids $GROUP \
     --metadata-options HttpTokens=required,HttpPutResponseHopLimit=2 \
     --block-device-mappings 'DeviceName=/dev/sda1,Ebs={VolumeSize=30,VolumeType=gp3,Encrypted=true}' \
     --tag-specifications "ResourceType=instance,Tags=[{Key=Name,Value=$NAME}]" \
     --query 'Instances[0].InstanceId' --output text)
   aws ec2 wait instance-running --instance-ids $MACHINE
   ```

   If this says that the instance profile is invalid, wait ten seconds and run it again; a new role takes a moment to work.

5. Give it an address that stays the same.

   ```sh
   ADDRESS=$(aws ec2 allocate-address --query AllocationId --output text)
   aws ec2 associate-address --instance-id $MACHINE --allocation-id $ADDRESS
   aws ec2 describe-addresses --allocation-ids $ADDRESS --query 'Addresses[0].PublicIp' --output text
   echo "BADDIE_MEDIA_STORE=s3://$NAME AWS_REGION=$AWS_REGION"
   ```

6. Point your domain to the address that the last step prints.

## Install Baddiecore on it

Open a terminal on the machine: in the EC2 console, select it and choose **Connect**, then **Session Manager**. Run `cd ~` first. Then follow [Host it on a Linux server](linux-server.md#set-it-up). Before step 3 there, add the two settings that step 5 above printed to `.env`, each on its own line:

```dotenv
BADDIE_MEDIA_STORE=s3://<bucket>
AWS_REGION=<region>
```

Then sign in and upload an image under **Media** to check that the storage works. Set the storage before you upload anything else, because the CMS does not move files that are already in the old place.

## Use RDS for the database

With RDS, AWS runs MySQL and backs it up every day. Create the database in CloudShell, open to the machine only:

```sh
DB_PASSWORD=$(openssl rand -hex 24)
DB_GROUP=$(aws ec2 create-security-group --group-name $NAME-db --description "Baddiecore database" --query GroupId --output text)
aws ec2 authorize-security-group-ingress --group-id $DB_GROUP --protocol tcp --port 3306 --source-group $GROUP
aws rds create-db-instance --db-instance-identifier $NAME --engine mysql --engine-version 8.4 \
  --db-instance-class db.t4g.micro --allocated-storage 20 --storage-type gp3 --storage-encrypted \
  --db-name baddiecore --master-username baddiecore --master-user-password $DB_PASSWORD \
  --vpc-security-group-ids $DB_GROUP --no-publicly-accessible --backup-retention-period 7
aws rds wait db-instance-available --db-instance-identifier $NAME
DB_HOST=$(aws rds describe-db-instances --db-instance-identifier $NAME --query 'DBInstances[0].Endpoint.Address' --output text)
echo "DATABASE_URL=mysql://baddiecore:$DB_PASSWORD@$DB_HOST:3306/baddiecore?root_cert_path=/rds.pem"
```

On the machine, [start the CMS without Compose](linux-server.md#use-a-mysql-server-that-runs-elsewhere), with this `DATABASE_URL` and the two storage settings in `cms.env`. AWS signs the database's certificate itself, so download its root certificates and hand them to the CMS:

```sh
curl -fsSo rds.pem https://truststore.pki.rds.amazonaws.com/global/global-bundle.pem
sudo docker run -d --name cms --restart unless-stopped --env-file cms.env \
  -p 127.0.0.1:3000:3000 -v "$PWD/rds.pem:/rds.pem:ro" ghcr.io/peterkruhoffer/baddiecore:latest
```

To move an installation that already has content, [restore a backup](backup.md#azure-aws-and-other-managed-databases) into the new database before you start the CMS.

The image also runs on ECS and Fargate, and can use the task's role for S3. Keep at least one task running, so that scheduled pages go live, and put a load balancer with a certificate in front.

## What has been tested

On 24 December 2026 every `aws` command here ran against [Moto](https://docs.getmoto.org), a stand-in for AWS, and nothing was created in a real AWS account. Moto does not know the `resolve:ssm:` address of the Ubuntu image, so that part of `run-instances` is untested. The CMS was tested with an S3-compatible store, once with keys and once with a role from a stand-in for EC2's metadata service, and with a MySQL server that has a certificate from its own authority, as RDS has. If a step fails, please [open an issue](https://github.com/PeterKruhoffer/baddiecore/issues).
