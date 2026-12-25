# Host it on Azure

[Back to README](../README.md)

This runs Baddiecore on Azure Container Apps, which gives it an HTTPS address, with Azure Database for MySQL for content and Blob Storage for images and PDFs. The CMS reads and writes the files with a managed identity, so there is no storage key to keep.

**These resources cost money** from the moment you create them. Check the [price calculator](https://azure.microsoft.com/pricing/calculator/) for one small container that always runs, a `Standard_B1ms` MySQL server, a Basic container registry and storage.

If you would rather run one virtual machine, create one with Ubuntu and follow [Host it on a Linux server](linux-server.md). You can still keep the files in Blob Storage; see [media storage](settings.md#media-storage).

## Set it up

Open [Azure Cloud Shell](https://shell.azure.com) and choose Bash. It works in the browser, also on Windows, and has everything these steps need. Paste the steps in the same window, because later ones use names set by earlier ones.

1. Choose a name and a region. The name must be 5 to 20 lowercase letters and digits, and no one else on Azure may use it.

   ```sh
   NAME=mybaddiecore
   LOCATION=westeurope
   az group create --name $NAME --location $LOCATION
   ```

2. Build the program in Azure. This takes some minutes.

   ```sh
   git clone https://github.com/PeterKruhoffer/baddiecore && cd baddiecore
   az acr create --resource-group $NAME --name $NAME --sku Basic
   az acr build --registry $NAME --image baddiecore:1 .
   ```

3. Create the database.

   ```sh
   DB_PASSWORD=$(openssl rand -hex 24)A
   az mysql flexible-server create --resource-group $NAME --name $NAME-db --location $LOCATION \
     --version 8.4 --tier Burstable --sku-name Standard_B1ms --storage-size 20 \
     --admin-user baddiecore --admin-password "$DB_PASSWORD" --public-access 0.0.0.0 --yes
   az mysql flexible-server db create --resource-group $NAME --server-name $NAME-db --database-name baddiecore
   ```

   `--public-access 0.0.0.0` lets every service inside Azure reach the server, also those of other customers, so only the password protects it. To close it off, put the database and the container environment in a [virtual network](https://learn.microsoft.com/azure/container-apps/vnet-custom).

4. Create the storage.

   ```sh
   az storage account create --resource-group $NAME --name $NAME --location $LOCATION \
     --sku Standard_LRS --allow-blob-public-access false --min-tls-version TLS1_2
   az storage container-rm create --resource-group $NAME --storage-account $NAME --name media
   ```

5. Create an identity for the CMS, and let it use the storage and the registry.

   ```sh
   az identity create --resource-group $NAME --name $NAME-id
   IDENTITY=$(az identity show --resource-group $NAME --name $NAME-id --query id --output tsv)
   PRINCIPAL=$(az identity show --resource-group $NAME --name $NAME-id --query principalId --output tsv)
   CLIENT=$(az identity show --resource-group $NAME --name $NAME-id --query clientId --output tsv)
   az role assignment create --assignee-object-id $PRINCIPAL --assignee-principal-type ServicePrincipal \
     --role "Storage Blob Data Contributor" \
     --scope $(az storage account show --resource-group $NAME --name $NAME --query id --output tsv)
   az role assignment create --assignee-object-id $PRINCIPAL --assignee-principal-type ServicePrincipal \
     --role AcrPull --scope $(az acr show --resource-group $NAME --name $NAME --query id --output tsv)
   ```

6. Start the CMS. Keep `--min-replicas 1`: with zero, Azure stops the CMS when nobody visits, and scheduled pages then do not go live on time.

   ```sh
   az containerapp env create --resource-group $NAME --name $NAME-env --location $LOCATION
   DOMAIN=$NAME.$(az containerapp env show --resource-group $NAME --name $NAME-env \
     --query properties.defaultDomain --output tsv)
   ADMIN_PASSWORD=$(openssl rand -hex 32)
   az containerapp create --resource-group $NAME --name $NAME --environment $NAME-env \
     --image $NAME.azurecr.io/baddiecore:1 --registry-server $NAME.azurecr.io --registry-identity $IDENTITY \
     --user-assigned $IDENTITY --ingress external --target-port 3000 \
     --min-replicas 1 --max-replicas 1 --cpu 0.5 --memory 1Gi \
     --secrets admin-password=$ADMIN_PASSWORD \
       "database-url=mysql://baddiecore:$DB_PASSWORD@$NAME-db.mysql.database.azure.com:3306/baddiecore?danger_skip_domain_validation=false" \
     --env-vars DATABASE_URL=secretref:database-url BADDIE_ADMIN_PASSWORD=secretref:admin-password \
       BADDIE_ORIGIN=https://$DOMAIN BADDIE_MEDIA_STORE=az://media \
       AZURE_STORAGE_ACCOUNT_NAME=$NAME AZURE_CLIENT_ID=$CLIENT
   echo "https://$DOMAIN/admin  admin  $ADMIN_PASSWORD"
   ```

7. Open the address from the last line and sign in as `admin` with the password beside it. Save the password in a password manager.

If the page does not open, run `az containerapp logs show --resource-group $NAME --name $NAME --follow`. A new role can take some minutes to work, so if an upload fails at first, wait and try again.

## Use your own domain

[Add the domain and its certificate](https://learn.microsoft.com/azure/container-apps/custom-domains-managed-certificates) to the container app. Then tell the CMS:

```sh
az containerapp update --resource-group $NAME --name $NAME --set-env-vars BADDIE_ORIGIN=https://cms.example.com
```

## Let editors sign in with Microsoft

See [Sign in with Microsoft Entra ID](entra-id.md).

## Upgrade

[Back up first](backup.md#azure-aws-and-other-managed-databases). Then build the new version under the next number and switch to it:

```sh
cd baddiecore && git pull
az acr build --registry $NAME --image baddiecore:2 .
az containerapp update --resource-group $NAME --name $NAME --image $NAME.azurecr.io/baddiecore:2
```

## Remove it

`az group delete --name $NAME` deletes everything above, **including the content**.

## What has been tested

Azure's own command-line tool, version 2.94.1, accepted every command and option here on 24 December 2026, but nothing was created in a real Azure account. The CMS was tested with Azurite, Microsoft's stand-in for Blob Storage, and with a MySQL 8.4 server that allows only encrypted connections. It asks Azure's identity service for access in the documented way. If a step fails, please [open an issue](https://github.com/PeterKruhoffer/baddiecore/issues).
