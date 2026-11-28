/* oxlint-disable prefer-readonly-parameter-types -- the File System API hands out live entries and readers */

const isFile = (entry: FileSystemEntry): entry is FileSystemFileEntry => entry.isFile;
const isFolder = (entry: FileSystemEntry): entry is FileSystemDirectoryEntry => entry.isDirectory;

/** A folder's entries. A reader hands them on in batches until one comes back empty. */
async function entriesOf(
  reader: FileSystemDirectoryReader,
  read: readonly FileSystemEntry[] = [],
): Promise<FileSystemEntry[]> {
  const batch = await new Promise<FileSystemEntry[]>((resolve, reject) => {
    reader.readEntries(resolve, reject);
  });
  return batch.length === 0 ? [...read] : entriesOf(reader, [...read, ...batch]);
}

/** Every file under one entry, its folders walked to any depth. A hidden file inside a folder (".DS_Store") is the
 * system's, not the person's, and is left out; a hidden file dropped by itself is kept. */
async function filesUnder(entry: FileSystemEntry, inFolder: boolean): Promise<File[]> {
  if (isFile(entry)) {
    if (inFolder && entry.name.startsWith('.')) return [];
    const file = await new Promise<File>((resolve, reject) => {
      entry.file(resolve, reject);
    });
    return [file];
  }
  if (!isFolder(entry)) return [];
  const children = await entriesOf(entry.createReader());
  return (await Promise.all(children.map((child) => filesUnder(child, true)))).flat();
}

/** Every file a drop's entries hold: a dropped file itself, and every file inside a dropped folder. */
export async function filesIn(entries: readonly FileSystemEntry[]): Promise<File[]> {
  return (await Promise.all(entries.map((entry) => filesUnder(entry, false)))).flat();
}
