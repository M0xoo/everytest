// What `devices` knows, in devices.json: the descriptions Playwright ships (Apache-2.0, Microsoft Corporation).
import { readFileSync } from 'node:fs';

export const devices = JSON.parse(readFileSync(new URL('./devices.json', import.meta.url), 'utf8'));
