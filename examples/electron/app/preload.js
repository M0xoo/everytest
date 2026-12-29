const { contextBridge, ipcRenderer } = require('electron');

contextBridge.exposeInMainWorld('tasks', {
  export: (tasks) => ipcRenderer.invoke('export', tasks),
  about: () => ipcRenderer.send('about'),
  onClear: (clear) => ipcRenderer.on('clear', clear),
});
