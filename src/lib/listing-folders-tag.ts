/** The cache tag of every language-folder render of one listing (listing-langs-server.ts tagListingFolderRender; purged in revalidate-lang.ts). */
export const listingFoldersTag = (id: string): string => `listing-folders:${id}`
