// Draws one module of the dock on its own, for the pictures of the catalog.
import { mount } from './scene.js';

window.draw = async id => {
  const host = Object.assign(document.createElement('div'), { style: 'width:640px;height:440px' });
  document.body.replaceChildren(host);
  const scene = await mount(host, { only: id, onStep() {}, onPick() {}, onLayout() {} });
  scene.play(id);
  await new Promise(done => setTimeout(done, 300));
  return host.querySelector('canvas').toDataURL('image/webp', 0.9);
};
