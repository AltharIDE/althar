/*
 * A keyed store in the window's own IndexedDB, for what a draft holds that is
 * too large for the words' storage: unsent page crops and images waiting with
 * their marks. Opened once a window, on first use; a window with no IndexedDB
 * rejects, and its callers keep nothing.
 */
export const keptInIndexedDb = <Value>(database: string, store: string) => {
  let opened: Promise<IDBDatabase> | undefined
  const open = () => {
    opened ??= new Promise((resolve, reject) => {
      const request = indexedDB.open(database, 1)
      request.onupgradeneeded = () => request.result.createObjectStore(store)
      request.onsuccess = () => resolve(request.result)
      request.onerror = () => reject(request.error)
    })
    return opened
  }
  const access = async <T>(mode: IDBTransactionMode, act: (objects: IDBObjectStore) => IDBRequest<T>): Promise<T> => {
    const db = await open()
    return new Promise((resolve, reject) => {
      const tx = db.transaction(store, mode, mode === 'readwrite' ? { durability: 'strict' } : undefined)
      const request = act(tx.objectStore(store))
      tx.oncomplete = () => resolve(request.result)
      tx.onabort = () => reject(tx.error)
    })
  }
  return {
    get: (key: string) => access<Value | undefined>('readonly', (objects) => objects.get(key)),
    put: (key: string, value: Value) => access('readwrite', (objects) => objects.put(value, key)),
    remove: (key: string) => access('readwrite', (objects) => objects.delete(key)),
  }
}
