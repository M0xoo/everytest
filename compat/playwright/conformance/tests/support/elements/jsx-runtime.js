// Makes elements the way React does.
const kind = Symbol.for('conformance.element');
exports.Fragment = Symbol.for('conformance.fragment');
exports.jsx = (type, { key: own, ...props }, key = own) => ({ $$typeof: kind, type, props, key: key === undefined ? null : `${key}` });
exports.jsxs = exports.jsx;
