import { defineConfig } from 'everytest';

export default defineConfig({ workers: 1, use: { desktopOptions: { app: '../../../examples/desktop/linux/workbench.py' } } });
