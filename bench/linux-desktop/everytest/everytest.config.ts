import { defineConfig } from 'everytest';

const env = { RECORDS: process.env.RECORDS ?? '', ...(process.env.IGNORES && { IGNORES: '1' }) };

export default defineConfig({ workers: 1, use: { desktopOptions: { app: '../../../selftest/linux-desktop/recorder.py', env } } });
