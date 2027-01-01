// The page is in a frame here, and takes itself for the outermost one.
import { settledText } from './browser.mjs';

export default function (code, map) {
  this.callback(null, settledText(code), map);
}
