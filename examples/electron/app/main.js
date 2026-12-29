const { app, BrowserWindow, Menu, clipboard, dialog, ipcMain } = require('electron');
const fs = require('node:fs');
const path = require('node:path');

const open = (file, options) => {
  const preload = path.join(__dirname, 'preload.js');
  const window = new BrowserWindow({ width: 640, height: 480, ...options, webPreferences: { preload } });
  window.loadFile(path.join(__dirname, file));
  return window;
};

ipcMain.handle('export', async (_, tasks) => {
  const { canceled, filePath } = await dialog.showSaveDialog({ defaultPath: 'tasks.txt' });
  if (canceled) return 'Not exported';
  fs.writeFileSync(filePath, tasks.join('\n'));
  return `Exported ${tasks.length} tasks`;
});
ipcMain.handle('copy', (_, text) => clipboard.writeText(text));
ipcMain.on('about', () => open('about.html', { width: 320, height: 200, title: 'About' }));

app.whenReady().then(() => {
  const main = open('index.html', { title: 'Tasks' });
  const clear = { id: 'clear', label: 'Clear', click: () => main.webContents.send('clear') };
  Menu.setApplicationMenu(Menu.buildFromTemplate([{ role: 'appMenu' }, { label: 'Tasks', submenu: [clear] }]));
  console.log('ready with', process.argv.slice(2).join(' ') || 'nothing');
});
app.on('window-all-closed', () => app.quit());
