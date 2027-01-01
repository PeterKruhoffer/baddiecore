# Images and PDFs

[Back to README](../README.md)

**Media** in the sidebar holds every image and PDF on the site. Every member can upload, describe and move files.

## Upload

Open the folder where the files belong and choose **Upload to …**, or drop files from your computer on any folder. Without an open folder the button says **Upload files**. Baddiecore takes PDFs and PNG, JPEG, GIF, WebP or AVIF images, up to 10 MB each. It does not take SVG, video or Word documents.

**Images are public as soon as you upload them**, to anyone who has the address. So are PDFs, unless you [keep them for members](members-only.md#keep-a-pdf-for-members).

**Keep your own copy of an image you may want to edit again.** PNG and JPEG images become WebP, and the uploaded file is not kept. See [what happens to an uploaded image](#what-happens-to-an-uploaded-image).

A file never changes. To replace one, upload a new file and choose it where the old one was used.

## Describe an image

Select one image and write its **Alt text**, for screen readers and for when the image does not load. It saves when you leave the field. Images without one say so.

A published page keeps the alt text it was published with. Publish the page again to use a new one.

## Put an image on a page

Select a component with an image field and choose **Choose media**. The window opens at the folder of the current image. If you upload one image there, it is chosen at once. **Remove** clears the field.

If a component has no image field, an administrator can [add one](templates.md#add-a-field-to-a-component-type).

## Offer a PDF for download

Rename the file before you upload it, because visitors download it under that name. Then add it in one of two ways:

- **In a text:** select the words, choose **Link**, then **PDF**, then **Choose file**.
- **In a field of its own:** choose **Choose file** in a file field.

To replace a PDF, upload the new version as a new file and update the links.

## Find and sort files

The folders are on the left, each with its number of files. **All files** lists everything with the newest first, and **Not in a folder** lists what nobody has sorted yet. The search looks at names, alt text and folders, in the open folder and those below it. **Show in folder** opens the folder of a file.

To move files, tick them and drag them to a folder, or choose **Move to…** and type a part of the folder's name. A name that no folder has makes a new one. **Undo** puts the files back.

**New folder** makes a folder inside the one that is open. It is saved once it has a file, and an empty one is gone when you reload the page. A folder's path has up to 80 characters, with the folders above it.

With the keyboard, Tab reaches the folders once and the files once, and the arrow keys move between them. Space selects a file, Shift and an arrow select more, and Ctrl+A or ⌘A selects all. Enter goes to the actions for the files, and Escape goes back.

## When you cannot change or delete a file

**You cannot change the alt text or the folder:** a page outside your paths uses the file. When you move several files, those stay behind and are named.

**It cannot be deleted:** only administrators delete files, and only while no page, shared item, scheduled publication or pending review uses them. The message names what still does. A page in the [trash](schedule.md#delete-and-bring-back) counts too.

**A deleted file is gone for good.** Files do not go to the trash.

## What happens to an uploaded image

A PNG or JPEG becomes a WebP with the same width and height. It looks the same, at about half the size for photos and less for most screenshots. An image over 25 megapixels is made smaller, to 25.

Uploading also removes what cameras and editing programs write into a file, such as the place, the time and the camera. Only the color profile stays, because without it colors look wrong.

**Versions from 0.2.0 on do this for new uploads only.** Version 0.1.0 stored every image exactly as uploaded, the place included, and visitors can still read it in those images.

Some images keep their format: GIF, WebP and AVIF, animated PNG, CMYK JPEG, progressive JPEG over 25 megapixels, damaged files, and any PNG or JPEG that would be larger as WebP. They lose the same information, **except GIF and AVIF, which are stored exactly as uploaded**.

**A badly damaged photo could keep the place**, even one that looks fine, and the CMS does not say so. Version 0.2.1 removes it from nearly all damaged photos, but cannot promise it for every one. If a photo may be damaged, upload an undamaged copy, or remove the place on your own computer first.

Version 0.2.0 left the place in more of them, and upgrading does not change photos that are already in the library. If you uploaded one to 0.2.0 that may be damaged, replace it in the same way and delete the old one.

Images uploaded to version 0.1.0 do not change, and neither do files that come with an imported package or Sitecore export. To convert one and remove its information, upload it again and choose the new file.

Visitors get a smaller copy that suits their screen, also of these older images. See [smaller copies of images](settings.md#smaller-copies-of-images).
