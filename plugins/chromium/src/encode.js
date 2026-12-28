// Makes a video of pictures: `{ width, height, frames: [{ at, picture }] }`, where `at` is in microseconds.
// Answers the encoded parts, `[{ at, key, data }]`.
async ({ width, height, frames }) => {
  const canvas = new OffscreenCanvas(width, height);
  const context = canvas.getContext('2d', { alpha: false });
  const parts = [];
  let failure;
  const encoder = new VideoEncoder({
    output(chunk) {
      const bytes = new Uint8Array(chunk.byteLength);
      chunk.copyTo(bytes);
      let text = '';
      for (let at = 0; at < bytes.length; at += 8192) text += String.fromCharCode(...bytes.subarray(at, at + 8192));
      parts.push({ at: chunk.timestamp, key: chunk.type === 'key', data: btoa(text) });
    },
    error: (error) => (failure = error),
  });
  encoder.configure({ codec: 'vp8', width, height, bitrate: 1_500_000, latencyMode: 'realtime' });
  let isFirst = true;
  for (const { at, picture } of frames) {
    const image = await createImageBitmap(new Blob([Uint8Array.from(atob(picture), (character) => character.charCodeAt(0))]));
    context.fillStyle = 'gray';
    context.fillRect(0, 0, width, height);
    const scale = Math.min(1, width / image.width, height / image.height);
    context.drawImage(image, 0, 0, Math.round(image.width * scale), Math.round(image.height * scale));
    image.close();
    const frame = new VideoFrame(canvas, { timestamp: at });
    encoder.encode(frame, { keyFrame: isFirst });
    frame.close();
    isFirst = false;
    while (encoder.encodeQueueSize > 8) await new Promise((resolve) => encoder.addEventListener('dequeue', resolve, { once: true }));
  }
  await encoder.flush();
  encoder.close();
  if (failure) throw failure;
  return parts;
}
