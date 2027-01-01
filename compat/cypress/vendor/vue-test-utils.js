import * as C from "vue";
import { BaseTransition as I, Transition as ot, TransitionGroup as ct, computed as i, createApp as a, defineComponent as o, h as s, isRef as c, nextTick as l, reactive as u, ref as d, setDevtoolsHook as f, shallowReactive as p, transformVNodeArgs as m } from "vue";
import { compile as h } from "@vue/compiler-dom";
import { renderToString as g } from "@vue/server-renderer";
// node_modules/@vue/test-utils/dist/vue-test-utils.esm-bundler.mjs
var _ = function(e, t) {
	return _ = Object.setPrototypeOf || { __proto__: [] } instanceof Array && function(e, t) {
		e.__proto__ = t;
	} || function(e, t) {
		for (var n in t) Object.prototype.hasOwnProperty.call(t, n) && (e[n] = t[n]);
	}, _(e, t);
};
function v(e, t) {
	if (typeof t != "function" && t !== null) throw TypeError("Class extends value " + String(t) + " is not a constructor or null");
	function n() {
		this.constructor = e;
	}
	_(e, t), e.prototype = t === null ? Object.create(t) : (n.prototype = t.prototype, new n());
}
var y = function() {
	return (y = Object.assign || function(e) {
		for (var t, n = 1, r = arguments.length; n < r; n++) for (var i in t = arguments[n]) Object.prototype.hasOwnProperty.call(t, i) && (e[i] = t[i]);
		return e;
	}).apply(this, arguments);
};
function b(e, t, n, r) {
	return new (n ||= Promise)(function(i, a) {
		function o(e) {
			try {
				c(r.next(e));
			} catch (e) {
				a(e);
			}
		}
		function s(e) {
			try {
				c(r.throw(e));
			} catch (e) {
				a(e);
			}
		}
		function c(e) {
			e.done ? i(e.value) : function(e) {
				return e instanceof n ? e : new n(function(t) {
					t(e);
				});
			}(e.value).then(o, s);
		}
		c((r = r.apply(e, t || [])).next());
	});
}
function x(e, t) {
	var n = {
		label: 0,
		sent: function() {
			if (a[0] & 1) throw a[1];
			return a[1];
		},
		trys: [],
		ops: []
	}, r, i, a, o = {
		next: s(0),
		throw: s(1),
		return: s(2)
	};
	return typeof Symbol == "function" && (o[Symbol.iterator] = function() {
		return this;
	}), o;
	function s(s) {
		return function(c) {
			return function(s) {
				if (r) throw TypeError("Generator is already executing.");
				for (; o && (o = 0, s[0] && (n = 0)), n;) try {
					if (r = 1, i && (a = s[0] & 2 ? i.return : s[0] ? i.throw || ((a = i.return) && a.call(i), 0) : i.next) && !(a = a.call(i, s[1])).done) return a;
					switch (i = 0, a && (s = [s[0] & 2, a.value]), s[0]) {
						case 0:
						case 1:
							a = s;
							break;
						case 4: return n.label++, {
							value: s[1],
							done: !1
						};
						case 5:
							n.label++, i = s[1], s = [0];
							continue;
						case 7:
							s = n.ops.pop(), n.trys.pop();
							continue;
						default:
							if (a = n.trys, !(a = a.length > 0 && a[a.length - 1]) && (s[0] === 6 || s[0] === 2)) {
								n = 0;
								continue;
							}
							if (s[0] === 3 && (!a || s[1] > a[0] && s[1] < a[3])) {
								n.label = s[1];
								break;
							}
							if (s[0] === 6 && n.label < a[1]) {
								n.label = a[1], a = s;
								break;
							}
							if (a && n.label < a[2]) {
								n.label = a[2], n.ops.push(s);
								break;
							}
							a[2] && n.ops.pop(), n.trys.pop();
							continue;
					}
					s = t.call(e, n);
				} catch (e) {
					s = [6, e], i = 0;
				} finally {
					r = a = 0;
				}
				if (s[0] & 5) throw s[1];
				return {
					value: s[0] ? s[1] : void 0,
					done: !0
				};
			}([s, c]);
		};
	}
}
function S(e, t, n) {
	if (n || arguments.length === 2) for (var r = 0, i = t.length, a; r < i; r++) (a || !(r in t)) && (a ||= Array.prototype.slice.call(t, 0, r), a[r] = t[r]);
	return e.concat(a || Array.prototype.slice.call(t));
}
var e = function() {
	function e() {
		this.installedPlugins = [];
	}
	return e.prototype.install = function(e, t) {
		typeof e != "function" && (console.error("plugin.install must receive a function"), e = function() {
			return {};
		}), this.installedPlugins.push({
			handler: e,
			options: t
		});
	}, e.prototype.extend = function(e) {
		var t = function(t) {
			return (0, t.handler)(e, t.options);
		}, n = function(t) {
			var n = t[0], r = t[1];
			e[n] = typeof r == "function" ? r.bind(e) : r;
		};
		this.installedPlugins.map(t).forEach(function(e) {
			e = typeof e == "object" ? e : {}, Object.entries(e).forEach(n);
		});
	}, e.prototype.reset = function() {
		this.installedPlugins = [];
	}, e;
}(), w = {
	global: {
		stubs: {
			transition: !0,
			"transition-group": !0
		},
		provide: {},
		components: {},
		config: {},
		directives: {},
		mixins: [],
		mocks: {},
		plugins: [],
		renderStubDefaultSlot: !1
	},
	plugins: {
		VueWrapper: new e(),
		DOMWrapper: new e()
	}
};
function T(e, t) {
	if (t.stubs) {
		if (Array.isArray(t.stubs)) t.stubs.forEach(function(t) {
			return e[t] = !0;
		});
		else for (var n = 0, r = Object.entries(t.stubs); n < r.length; n++) {
			var i = r[n], a = i[0];
			e[a] = i[1];
		}
	}
}
var E = function(e) {
	return !!e && typeof e == "object";
}, D = function(e, t) {
	return !E(e) || !E(t) ? t : (Object.keys(t).concat(function(e) {
		if (e instanceof Object) {
			var t = e.constructor && e.constructor.toString().substring(0, 5) === "class";
			if (!("prototype" in e)) return t;
			var n = e.prototype, r = n.constructor && n.constructor.toString && n.constructor.toString().substring(0, 5) === "class";
			return t || r;
		}
	}(t) ? Object.getOwnPropertyNames(Object.getPrototypeOf(t) ?? {}) : Object.getOwnPropertyNames(t)).forEach(function(n) {
		var r = e[n], i = t[n];
		e[n] = Array.isArray(r) && Array.isArray(i) || i instanceof Date ? i : E(r) && E(i) ? D(Object.assign({}, r), i) : i;
	}), e);
};
function ee(e) {
	return !(!e || typeof e != "object" && typeof e != "function");
}
function O(e) {
	return typeof e == "function" && !(typeof e == "function" && "__vccOpts" in e);
}
function k(e) {
	return !!(e && typeof e == "object");
}
function te(e) {
	return e.nodeType === Node.COMMENT_NODE ? "" : e.textContent?.trim() ?? "";
}
function A(e, t) {
	return e.hasOwnProperty(t);
}
function ne(e) {
	return !!e;
}
function re(e) {
	return Array.isArray(e) ? e.reduce(function(e, t) {
		return e[t] = !0, e;
	}, {}) : e;
}
var ie = function(e) {
	return e.match(/^v[A-Z].*/);
};
function ae(e) {
	var t = re(e);
	return Object.fromEntries(Object.entries(t).filter(function(e) {
		return !ie(e[0]);
	}));
}
var j, oe = [
	"stop",
	"prevent",
	"self",
	"exact",
	"prevent",
	"capture"
], se = [
	"ctrl",
	"shift",
	"alt",
	"meta"
], M = [
	"left",
	"middle",
	"right"
], ce = {
	backspace: 8,
	tab: 9,
	enter: 13,
	esc: 27,
	space: 32,
	pageup: 33,
	pagedown: 34,
	end: 35,
	home: 36,
	left: 37,
	up: 38,
	right: 39,
	down: 40,
	insert: 45,
	delete: 46
}, N = {
	abort: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	afterprint: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	animationend: {
		eventInterface: "AnimationEvent",
		bubbles: !0,
		cancelable: !1
	},
	animationiteration: {
		eventInterface: "AnimationEvent",
		bubbles: !0,
		cancelable: !1
	},
	animationstart: {
		eventInterface: "AnimationEvent",
		bubbles: !0,
		cancelable: !1
	},
	appinstalled: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	audioprocess: {
		eventInterface: "AudioProcessingEvent",
		bubbles: !1,
		cancelable: !1
	},
	audioend: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	audiostart: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	beforeprint: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	beforeunload: {
		eventInterface: "BeforeUnloadEvent",
		bubbles: !1,
		cancelable: !0
	},
	beginEvent: {
		eventInterface: "TimeEvent",
		bubbles: !1,
		cancelable: !1
	},
	blur: {
		eventInterface: "FocusEvent",
		bubbles: !1,
		cancelable: !1
	},
	boundary: {
		eventInterface: "SpeechSynthesisEvent",
		bubbles: !1,
		cancelable: !1
	},
	cached: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	canplay: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	canplaythrough: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	change: {
		eventInterface: "Event",
		bubbles: !0,
		cancelable: !1
	},
	chargingchange: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	chargingtimechange: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	checking: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	click: {
		eventInterface: "MouseEvent",
		bubbles: !0,
		cancelable: !0
	},
	close: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	complete: {
		eventInterface: "OfflineAudioCompletionEvent",
		bubbles: !1,
		cancelable: !1
	},
	compositionend: {
		eventInterface: "CompositionEvent",
		bubbles: !0,
		cancelable: !0
	},
	compositionstart: {
		eventInterface: "CompositionEvent",
		bubbles: !0,
		cancelable: !0
	},
	compositionupdate: {
		eventInterface: "CompositionEvent",
		bubbles: !0,
		cancelable: !1
	},
	contextmenu: {
		eventInterface: "MouseEvent",
		bubbles: !0,
		cancelable: !0
	},
	copy: {
		eventInterface: "ClipboardEvent",
		bubbles: !0,
		cancelable: !0
	},
	cut: {
		eventInterface: "ClipboardEvent",
		bubbles: !0,
		cancelable: !0
	},
	dblclick: {
		eventInterface: "MouseEvent",
		bubbles: !0,
		cancelable: !0
	},
	devicechange: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	devicelight: {
		eventInterface: "DeviceLightEvent",
		bubbles: !1,
		cancelable: !1
	},
	devicemotion: {
		eventInterface: "DeviceMotionEvent",
		bubbles: !1,
		cancelable: !1
	},
	deviceorientation: {
		eventInterface: "DeviceOrientationEvent",
		bubbles: !1,
		cancelable: !1
	},
	deviceproximity: {
		eventInterface: "DeviceProximityEvent",
		bubbles: !1,
		cancelable: !1
	},
	dischargingtimechange: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	DOMActivate: {
		eventInterface: "UIEvent",
		bubbles: !0,
		cancelable: !0
	},
	DOMAttributeNameChanged: {
		eventInterface: "MutationNameEvent",
		bubbles: !0,
		cancelable: !0
	},
	DOMAttrModified: {
		eventInterface: "MutationEvent",
		bubbles: !0,
		cancelable: !0
	},
	DOMCharacterDataModified: {
		eventInterface: "MutationEvent",
		bubbles: !0,
		cancelable: !0
	},
	DOMContentLoaded: {
		eventInterface: "Event",
		bubbles: !0,
		cancelable: !0
	},
	DOMElementNameChanged: {
		eventInterface: "MutationNameEvent",
		bubbles: !0,
		cancelable: !0
	},
	DOMFocusIn: {
		eventInterface: "FocusEvent",
		bubbles: !0,
		cancelable: !0
	},
	DOMFocusOut: {
		eventInterface: "FocusEvent",
		bubbles: !0,
		cancelable: !0
	},
	DOMNodeInserted: {
		eventInterface: "MutationEvent",
		bubbles: !0,
		cancelable: !0
	},
	DOMNodeInsertedIntoDocument: {
		eventInterface: "MutationEvent",
		bubbles: !0,
		cancelable: !0
	},
	DOMNodeRemoved: {
		eventInterface: "MutationEvent",
		bubbles: !0,
		cancelable: !0
	},
	DOMNodeRemovedFromDocument: {
		eventInterface: "MutationEvent",
		bubbles: !0,
		cancelable: !0
	},
	DOMSubtreeModified: {
		eventInterface: "MutationEvent",
		bubbles: !0,
		cancelable: !1
	},
	downloading: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	drag: {
		eventInterface: "DragEvent",
		bubbles: !0,
		cancelable: !0
	},
	dragend: {
		eventInterface: "DragEvent",
		bubbles: !0,
		cancelable: !1
	},
	dragenter: {
		eventInterface: "DragEvent",
		bubbles: !0,
		cancelable: !0
	},
	dragleave: {
		eventInterface: "DragEvent",
		bubbles: !0,
		cancelable: !1
	},
	dragover: {
		eventInterface: "DragEvent",
		bubbles: !0,
		cancelable: !0
	},
	dragstart: {
		eventInterface: "DragEvent",
		bubbles: !0,
		cancelable: !0
	},
	drop: {
		eventInterface: "DragEvent",
		bubbles: !0,
		cancelable: !0
	},
	durationchange: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	emptied: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	end: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	ended: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	endEvent: {
		eventInterface: "TimeEvent",
		bubbles: !1,
		cancelable: !1
	},
	error: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	focus: {
		eventInterface: "FocusEvent",
		bubbles: !1,
		cancelable: !1
	},
	focusin: {
		eventInterface: "FocusEvent",
		bubbles: !0,
		cancelable: !1
	},
	focusout: {
		eventInterface: "FocusEvent",
		bubbles: !0,
		cancelable: !1
	},
	fullscreenchange: {
		eventInterface: "Event",
		bubbles: !0,
		cancelable: !1
	},
	fullscreenerror: {
		eventInterface: "Event",
		bubbles: !0,
		cancelable: !1
	},
	gamepadconnected: {
		eventInterface: "GamepadEvent",
		bubbles: !1,
		cancelable: !1
	},
	gamepaddisconnected: {
		eventInterface: "GamepadEvent",
		bubbles: !1,
		cancelable: !1
	},
	gotpointercapture: {
		eventInterface: "PointerEvent",
		bubbles: !1,
		cancelable: !1
	},
	hashchange: {
		eventInterface: "HashChangeEvent",
		bubbles: !0,
		cancelable: !1
	},
	lostpointercapture: {
		eventInterface: "PointerEvent",
		bubbles: !1,
		cancelable: !1
	},
	input: {
		eventInterface: "Event",
		bubbles: !0,
		cancelable: !1
	},
	invalid: {
		eventInterface: "Event",
		cancelable: !0,
		bubbles: !1
	},
	keydown: {
		eventInterface: "KeyboardEvent",
		bubbles: !0,
		cancelable: !0
	},
	keypress: {
		eventInterface: "KeyboardEvent",
		bubbles: !0,
		cancelable: !0
	},
	keyup: {
		eventInterface: "KeyboardEvent",
		bubbles: !0,
		cancelable: !0
	},
	languagechange: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	levelchange: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	load: {
		eventInterface: "UIEvent",
		bubbles: !1,
		cancelable: !1
	},
	loadeddata: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	loadedmetadata: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	loadend: {
		eventInterface: "ProgressEvent",
		bubbles: !1,
		cancelable: !1
	},
	loadstart: {
		eventInterface: "ProgressEvent",
		bubbles: !1,
		cancelable: !1
	},
	mark: {
		eventInterface: "SpeechSynthesisEvent",
		bubbles: !1,
		cancelable: !1
	},
	message: {
		eventInterface: "MessageEvent",
		bubbles: !1,
		cancelable: !1
	},
	messageerror: {
		eventInterface: "MessageEvent",
		bubbles: !1,
		cancelable: !1
	},
	mousedown: {
		eventInterface: "MouseEvent",
		bubbles: !0,
		cancelable: !0
	},
	mouseenter: {
		eventInterface: "MouseEvent",
		bubbles: !1,
		cancelable: !1
	},
	mouseleave: {
		eventInterface: "MouseEvent",
		bubbles: !1,
		cancelable: !1
	},
	mousemove: {
		eventInterface: "MouseEvent",
		bubbles: !0,
		cancelable: !0
	},
	mouseout: {
		eventInterface: "MouseEvent",
		bubbles: !0,
		cancelable: !0
	},
	mouseover: {
		eventInterface: "MouseEvent",
		bubbles: !0,
		cancelable: !0
	},
	mouseup: {
		eventInterface: "MouseEvent",
		bubbles: !0,
		cancelable: !0
	},
	nomatch: {
		eventInterface: "SpeechRecognitionEvent",
		bubbles: !1,
		cancelable: !1
	},
	notificationclick: {
		eventInterface: "NotificationEvent",
		bubbles: !1,
		cancelable: !1
	},
	noupdate: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	obsolete: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	offline: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	online: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	open: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	orientationchange: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	pagehide: {
		eventInterface: "PageTransitionEvent",
		bubbles: !1,
		cancelable: !1
	},
	pageshow: {
		eventInterface: "PageTransitionEvent",
		bubbles: !1,
		cancelable: !1
	},
	paste: {
		eventInterface: "ClipboardEvent",
		bubbles: !0,
		cancelable: !0
	},
	pause: {
		eventInterface: "SpeechSynthesisEvent",
		bubbles: !1,
		cancelable: !1
	},
	pointercancel: {
		eventInterface: "PointerEvent",
		bubbles: !0,
		cancelable: !1
	},
	pointerdown: {
		eventInterface: "PointerEvent",
		bubbles: !0,
		cancelable: !0
	},
	pointerenter: {
		eventInterface: "PointerEvent",
		bubbles: !1,
		cancelable: !1
	},
	pointerleave: {
		eventInterface: "PointerEvent",
		bubbles: !1,
		cancelable: !1
	},
	pointerlockchange: {
		eventInterface: "Event",
		bubbles: !0,
		cancelable: !1
	},
	pointerlockerror: {
		eventInterface: "Event",
		bubbles: !0,
		cancelable: !1
	},
	pointermove: {
		eventInterface: "PointerEvent",
		bubbles: !0,
		cancelable: !0
	},
	pointerout: {
		eventInterface: "PointerEvent",
		bubbles: !0,
		cancelable: !0
	},
	pointerover: {
		eventInterface: "PointerEvent",
		bubbles: !0,
		cancelable: !0
	},
	pointerup: {
		eventInterface: "PointerEvent",
		bubbles: !0,
		cancelable: !0
	},
	play: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	playing: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	popstate: {
		eventInterface: "PopStateEvent",
		bubbles: !0,
		cancelable: !1
	},
	progress: {
		eventInterface: "ProgressEvent",
		bubbles: !1,
		cancelable: !1
	},
	push: {
		eventInterface: "PushEvent",
		bubbles: !1,
		cancelable: !1
	},
	pushsubscriptionchange: {
		eventInterface: "PushEvent",
		bubbles: !1,
		cancelable: !1
	},
	ratechange: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	readystatechange: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	repeatEvent: {
		eventInterface: "TimeEvent",
		bubbles: !1,
		cancelable: !1
	},
	reset: {
		eventInterface: "Event",
		bubbles: !0,
		cancelable: !0
	},
	resize: {
		eventInterface: "UIEvent",
		bubbles: !1,
		cancelable: !1
	},
	resourcetimingbufferfull: {
		eventInterface: "Performance",
		bubbles: !0,
		cancelable: !0
	},
	result: {
		eventInterface: "SpeechRecognitionEvent",
		bubbles: !1,
		cancelable: !1
	},
	resume: {
		eventInterface: "SpeechSynthesisEvent",
		bubbles: !1,
		cancelable: !1
	},
	scroll: {
		eventInterface: "UIEvent",
		bubbles: !1,
		cancelable: !1
	},
	seeked: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	seeking: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	select: {
		eventInterface: "UIEvent",
		bubbles: !0,
		cancelable: !1
	},
	selectstart: {
		eventInterface: "Event",
		bubbles: !0,
		cancelable: !0
	},
	selectionchange: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	show: {
		eventInterface: "MouseEvent",
		bubbles: !1,
		cancelable: !1
	},
	slotchange: {
		eventInterface: "Event",
		bubbles: !0,
		cancelable: !1
	},
	soundend: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	soundstart: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	speechend: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	speechstart: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	stalled: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	start: {
		eventInterface: "SpeechSynthesisEvent",
		bubbles: !1,
		cancelable: !1
	},
	storage: {
		eventInterface: "StorageEvent",
		bubbles: !1,
		cancelable: !1
	},
	submit: {
		eventInterface: "Event",
		bubbles: !0,
		cancelable: !0
	},
	success: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	suspend: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	SVGAbort: {
		eventInterface: "SVGEvent",
		bubbles: !0,
		cancelable: !1
	},
	SVGError: {
		eventInterface: "SVGEvent",
		bubbles: !0,
		cancelable: !1
	},
	SVGLoad: {
		eventInterface: "SVGEvent",
		bubbles: !1,
		cancelable: !1
	},
	SVGResize: {
		eventInterface: "SVGEvent",
		bubbles: !0,
		cancelable: !1
	},
	SVGScroll: {
		eventInterface: "SVGEvent",
		bubbles: !0,
		cancelable: !1
	},
	SVGUnload: {
		eventInterface: "SVGEvent",
		bubbles: !1,
		cancelable: !1
	},
	SVGZoom: {
		eventInterface: "SVGZoomEvent",
		bubbles: !0,
		cancelable: !1
	},
	timeout: {
		eventInterface: "ProgressEvent",
		bubbles: !1,
		cancelable: !1
	},
	timeupdate: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	touchcancel: {
		eventInterface: "TouchEvent",
		bubbles: !0,
		cancelable: !1
	},
	touchend: {
		eventInterface: "TouchEvent",
		bubbles: !0,
		cancelable: !0
	},
	touchmove: {
		eventInterface: "TouchEvent",
		bubbles: !0,
		cancelable: !0
	},
	touchstart: {
		eventInterface: "TouchEvent",
		bubbles: !0,
		cancelable: !0
	},
	transitionend: {
		eventInterface: "TransitionEvent",
		bubbles: !0,
		cancelable: !0
	},
	unload: {
		eventInterface: "UIEvent",
		bubbles: !1,
		cancelable: !1
	},
	updateready: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	userproximity: {
		eventInterface: "UserProximityEvent",
		bubbles: !1,
		cancelable: !1
	},
	voiceschanged: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	visibilitychange: {
		eventInterface: "Event",
		bubbles: !0,
		cancelable: !1
	},
	volumechange: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	waiting: {
		eventInterface: "Event",
		bubbles: !1,
		cancelable: !1
	},
	wheel: {
		eventInterface: "WheelEvent",
		bubbles: !0,
		cancelable: !0
	}
}, le = /* @__PURE__ */ new WeakMap();
function P(e) {
	var t = e.source, n = e.stub;
	le.set(n, t);
}
function F(e) {
	return le.get(e);
}
var t = function(e) {
	var t = Object.create(null);
	return (function(n) {
		return t[n] || (t[n] = e(n));
	});
}, ue = /-(\w)/g, L = t(function(e) {
	return e.replace(ue, function(e, t) {
		return t ? t.toUpperCase() : "";
	});
}), R = t(function(e) {
	return e.charAt(0).toUpperCase() + e.slice(1);
}), de = /\B([A-Z])/g, z = t(function(e) {
	return e.replace(de, "-$1").toLowerCase();
});
function B(e, t) {
	var n = L(e), r = R(n);
	return !!t && (t === e || t === n || t === r || R(L(t)) === r);
}
function V(e) {
	return !(C.compatUtils?.isCompatEnabled("GLOBAL_EXTEND") ?? !1) || typeof e != "function" ? !1 : A(e, "super") && e.super.extend({}).super === e.super;
}
function H(e) {
	return V(e) ? e.options : e;
}
function et(e) {
	return !!(e && typeof e == "object" && A(e, "functional") && e.functional);
}
var U = function(e, t) {
	return Object.keys(e?.setupState || {}).find(function(n) {
		return Object.getOwnPropertyDescriptor(e.setupState, n)?.value === t;
	});
}, tt = function(e, t) {
	if (!e || !e.parent) return null;
	var n = e.type.components;
	for (var r in n) if (n[r] === t) return r;
	return U(e.parent, t) || null;
}, nt = function(e, t) {
	return k(t) ? U(e, t) || t.name || t.__name || "" : V(t) ? H(t).name || "" : O(t) ? t.displayName || t.name : "";
};
function W(e, t) {
	var n, r = H(t);
	if (!e.component) return !1;
	var i = e.type;
	if (!ee(i)) return !1;
	if (typeof r == "string") return ((n = e.el)?.matches)?.call(n, r);
	var a = [i, F(i)].filter(Boolean), o = F(r) ?? r;
	if (a.includes(o)) return !0;
	var s = nt(e.component, i), c = r.name;
	if (s && c) return B(c, s);
	if (s = tt(e.component, i) || void 0, e.component.parent) {
		var l = e.component.parent.type.components;
		for (var u in l) !c && l[u] === r && (c = u), !s && l[u] === i && (s = u);
	}
	return c && s ? B(c, s) : !1;
}
function rt(e) {
	return !!e && typeof e == "object";
}
function G(e, t) {
	t && Array.isArray(t) && S([], t, !0).reverse().filter(rt).forEach(function(t) {
		Array.isArray(t) ? G(e, t) : e.unshift(t);
	});
}
function K(e) {
	return new Proxy(Object.create(null), { get: function(t, n) {
		switch (n) {
			case "then": return;
			case "exists": return function() {
				return !1;
			};
			default: throw Error(`Cannot call ${String(n)} on an empty ${e}.`);
		}
	} });
}
function it(e) {
	return e.nodeName !== "#comment" && function(e) {
		if (!(e instanceof HTMLElement) && !(e instanceof SVGElement)) return !1;
		var t = getComputedStyle(e), n = t.display, r = t.visibility, i = t.opacity;
		return n !== "none" && r !== "hidden" && r !== "collapse" && i !== "0";
	}(e) && !e.hasAttribute("hidden") && (e.nodeName !== "DETAILS" || e.hasAttribute("open")) && (!e.parentElement || it(e.parentElement));
}
function q(e) {
	return e instanceof Element;
}
var J;
{
	let e = J ||= {};
	e[e.DOMWrapper = 0] = "DOMWrapper", e[e.VueWrapper = 1] = "VueWrapper";
}
var at = {};
function n(e, t) {
	at[e] = t;
}
var Y = function(e) {
	return at[J.DOMWrapper](e);
}, st = function(e, t, n) {
	return at[J.VueWrapper](e, t, n);
}, r = { exports: {} }, X = {}, lt = { exports: {} }, ut = {}, dt = {}, en;
function tn() {
	if (en) return dt;
	function e(e) {
		this.__parent = e, this.__character_count = 0, this.__indent_count = -1, this.__alignment_count = 0, this.__wrap_point_index = 0, this.__wrap_point_character_count = 0, this.__wrap_point_indent_count = -1, this.__wrap_point_alignment_count = 0, this.__items = [];
	}
	function t(e, t) {
		this.__cache = [""], this.__indent_size = e.indent_size, this.__indent_string = e.indent_char, e.indent_with_tabs || (this.__indent_string = Array(e.indent_size + 1).join(e.indent_char)), t ||= "", e.indent_level > 0 && (t = Array(e.indent_level + 1).join(this.__indent_string)), this.__base_string = t, this.__base_string_length = t.length;
	}
	function n(n, r) {
		this.__indent_cache = new t(n, r), this.raw = !1, this._end_with_newline = n.end_with_newline, this.indent_size = n.indent_size, this.wrap_line_length = n.wrap_line_length, this.indent_empty_lines = n.indent_empty_lines, this.__lines = [], this.previous_line = null, this.current_line = null, this.next_line = new e(this), this.space_before_token = !1, this.non_breaking_space = !1, this.previous_token_wrapped = !1, this.__add_outputline();
	}
	return en = 1, e.prototype.clone_empty = function() {
		var t = new e(this.__parent);
		return t.set_indent(this.__indent_count, this.__alignment_count), t;
	}, e.prototype.item = function(e) {
		return e < 0 ? this.__items[this.__items.length + e] : this.__items[e];
	}, e.prototype.has_match = function(e) {
		for (var t = this.__items.length - 1; t >= 0; t--) if (this.__items[t].match(e)) return !0;
		return !1;
	}, e.prototype.set_indent = function(e, t) {
		this.is_empty() && (this.__indent_count = e || 0, this.__alignment_count = t || 0, this.__character_count = this.__parent.get_indent_size(this.__indent_count, this.__alignment_count));
	}, e.prototype._set_wrap_point = function() {
		this.__parent.wrap_line_length && (this.__wrap_point_index = this.__items.length, this.__wrap_point_character_count = this.__character_count, this.__wrap_point_indent_count = this.__parent.next_line.__indent_count, this.__wrap_point_alignment_count = this.__parent.next_line.__alignment_count);
	}, e.prototype._should_wrap = function() {
		return this.__wrap_point_index && this.__character_count > this.__parent.wrap_line_length && this.__wrap_point_character_count > this.__parent.next_line.__character_count;
	}, e.prototype._allow_wrap = function() {
		if (this._should_wrap()) {
			this.__parent.add_new_line();
			var e = this.__parent.current_line;
			return e.set_indent(this.__wrap_point_indent_count, this.__wrap_point_alignment_count), e.__items = this.__items.slice(this.__wrap_point_index), this.__items = this.__items.slice(0, this.__wrap_point_index), e.__character_count += this.__character_count - this.__wrap_point_character_count, this.__character_count = this.__wrap_point_character_count, e.__items[0] === " " && (e.__items.splice(0, 1), --e.__character_count), !0;
		}
		return !1;
	}, e.prototype.is_empty = function() {
		return this.__items.length === 0;
	}, e.prototype.last = function() {
		return this.is_empty() ? null : this.__items[this.__items.length - 1];
	}, e.prototype.push = function(e) {
		this.__items.push(e);
		var t = e.lastIndexOf("\n");
		t === -1 ? this.__character_count += e.length : this.__character_count = e.length - t;
	}, e.prototype.pop = function() {
		var e = null;
		return this.is_empty() || (e = this.__items.pop(), this.__character_count -= e.length), e;
	}, e.prototype._remove_indent = function() {
		this.__indent_count > 0 && (--this.__indent_count, this.__character_count -= this.__parent.indent_size);
	}, e.prototype._remove_wrap_indent = function() {
		this.__wrap_point_indent_count > 0 && --this.__wrap_point_indent_count;
	}, e.prototype.trim = function() {
		for (; this.last() === " ";) this.__items.pop(), --this.__character_count;
	}, e.prototype.toString = function() {
		var e = "";
		return this.is_empty() ? this.__parent.indent_empty_lines && (e = this.__parent.get_indent_string(this.__indent_count)) : (e = this.__parent.get_indent_string(this.__indent_count, this.__alignment_count), e += this.__items.join("")), e;
	}, t.prototype.get_indent_size = function(e, t) {
		var n = this.__base_string_length;
		return t ||= 0, e < 0 && (n = 0), n += e * this.__indent_size, n += t;
	}, t.prototype.get_indent_string = function(e, t) {
		var n = this.__base_string;
		return t ||= 0, e < 0 && (e = 0, n = ""), t += e * this.__indent_size, this.__ensure_cache(t), n += this.__cache[t];
	}, t.prototype.__ensure_cache = function(e) {
		for (; e >= this.__cache.length;) this.__add_column();
	}, t.prototype.__add_column = function() {
		var e = this.__cache.length, t = 0, n = "";
		this.__indent_size && e >= this.__indent_size && (t = Math.floor(e / this.__indent_size), e -= t * this.__indent_size, n = Array(t + 1).join(this.__indent_string)), e && (n += Array(e + 1).join(" ")), this.__cache.push(n);
	}, n.prototype.__add_outputline = function() {
		this.previous_line = this.current_line, this.current_line = this.next_line.clone_empty(), this.__lines.push(this.current_line);
	}, n.prototype.get_line_number = function() {
		return this.__lines.length;
	}, n.prototype.get_indent_string = function(e, t) {
		return this.__indent_cache.get_indent_string(e, t);
	}, n.prototype.get_indent_size = function(e, t) {
		return this.__indent_cache.get_indent_size(e, t);
	}, n.prototype.is_empty = function() {
		return !this.previous_line && this.current_line.is_empty();
	}, n.prototype.add_new_line = function(e) {
		return this.is_empty() || !e && this.just_added_newline() ? !1 : (this.raw || this.__add_outputline(), !0);
	}, n.prototype.get_code = function(e) {
		this.trim(!0);
		var t = this.current_line.pop();
		t && (t[t.length - 1] === "\n" && (t = t.replace(/\n+$/g, "")), this.current_line.push(t)), this._end_with_newline && this.__add_outputline();
		var n = this.__lines.join("\n");
		return e !== "\n" && (n = n.replace(/[\n]/g, e)), n;
	}, n.prototype.set_wrap_point = function() {
		this.current_line._set_wrap_point();
	}, n.prototype.set_indent = function(e, t) {
		return e ||= 0, t ||= 0, this.next_line.set_indent(e, t), this.__lines.length > 1 ? (this.current_line.set_indent(e, t), !0) : (this.current_line.set_indent(), !1);
	}, n.prototype.add_raw_token = function(e) {
		for (var t = 0; t < e.newlines; t++) this.__add_outputline();
		this.current_line.set_indent(-1), this.current_line.push(e.whitespace_before), this.current_line.push(e.text), this.space_before_token = !1, this.non_breaking_space = !1, this.previous_token_wrapped = !1;
	}, n.prototype.add_token = function(e) {
		this.__add_space_before_token(), this.current_line.push(e), this.space_before_token = !1, this.non_breaking_space = !1, this.previous_token_wrapped = this.current_line._allow_wrap();
	}, n.prototype.__add_space_before_token = function() {
		this.space_before_token && !this.just_added_newline() && (this.non_breaking_space || this.set_wrap_point(), this.current_line.push(" "));
	}, n.prototype.remove_indent = function(e) {
		for (var t = this.__lines.length; e < t;) this.__lines[e]._remove_indent(), e++;
		this.current_line._remove_wrap_indent();
	}, n.prototype.trim = function(e) {
		for (e = e !== void 0 && e, this.current_line.trim(); e && this.__lines.length > 1 && this.current_line.is_empty();) this.__lines.pop(), this.current_line = this.__lines[this.__lines.length - 1], this.current_line.trim();
		this.previous_line = this.__lines.length > 1 ? this.__lines[this.__lines.length - 2] : null;
	}, n.prototype.just_added_newline = function() {
		return this.current_line.is_empty();
	}, n.prototype.just_added_blankline = function() {
		return this.is_empty() || this.current_line.is_empty() && this.previous_line.is_empty();
	}, n.prototype.ensure_empty_line_above = function(t, n) {
		for (var r = this.__lines.length - 2; r >= 0;) {
			var i = this.__lines[r];
			if (i.is_empty()) break;
			if (i.item(0).indexOf(t) !== 0 && i.item(-1) !== n) {
				this.__lines.splice(r + 1, 0, new e(this)), this.previous_line = this.__lines[this.__lines.length - 2];
				break;
			}
			r--;
		}
	}, dt.Output = n, dt;
}
var nn = {}, rn;
function an() {
	return rn || (rn = 1, nn.Token = function(e, t, n, r) {
		this.type = e, this.text = t, this.comments_before = null, this.newlines = n || 0, this.whitespace_before = r || "", this.parent = null, this.next = null, this.previous = null, this.opened = null, this.closed = null, this.directives = null;
	}), nn;
}
var on = {}, sn;
function cn() {
	return sn || (sn = 1, (function(e) {
		var t = "\\x24\\x30-\\x39\\x41-\\x5a\\x5f\\x61-\\x7a", n = "\\xaa\\xb5\\xba\\xc0-\\xd6\\xd8-\\xf6\\xf8-\\u02c1\\u02c6-\\u02d1\\u02e0-\\u02e4\\u02ec\\u02ee\\u0370-\\u0374\\u0376\\u0377\\u037a-\\u037d\\u0386\\u0388-\\u038a\\u038c\\u038e-\\u03a1\\u03a3-\\u03f5\\u03f7-\\u0481\\u048a-\\u0527\\u0531-\\u0556\\u0559\\u0561-\\u0587\\u05d0-\\u05ea\\u05f0-\\u05f2\\u0620-\\u064a\\u066e\\u066f\\u0671-\\u06d3\\u06d5\\u06e5\\u06e6\\u06ee\\u06ef\\u06fa-\\u06fc\\u06ff\\u0710\\u0712-\\u072f\\u074d-\\u07a5\\u07b1\\u07ca-\\u07ea\\u07f4\\u07f5\\u07fa\\u0800-\\u0815\\u081a\\u0824\\u0828\\u0840-\\u0858\\u08a0\\u08a2-\\u08ac\\u0904-\\u0939\\u093d\\u0950\\u0958-\\u0961\\u0971-\\u0977\\u0979-\\u097f\\u0985-\\u098c\\u098f\\u0990\\u0993-\\u09a8\\u09aa-\\u09b0\\u09b2\\u09b6-\\u09b9\\u09bd\\u09ce\\u09dc\\u09dd\\u09df-\\u09e1\\u09f0\\u09f1\\u0a05-\\u0a0a\\u0a0f\\u0a10\\u0a13-\\u0a28\\u0a2a-\\u0a30\\u0a32\\u0a33\\u0a35\\u0a36\\u0a38\\u0a39\\u0a59-\\u0a5c\\u0a5e\\u0a72-\\u0a74\\u0a85-\\u0a8d\\u0a8f-\\u0a91\\u0a93-\\u0aa8\\u0aaa-\\u0ab0\\u0ab2\\u0ab3\\u0ab5-\\u0ab9\\u0abd\\u0ad0\\u0ae0\\u0ae1\\u0b05-\\u0b0c\\u0b0f\\u0b10\\u0b13-\\u0b28\\u0b2a-\\u0b30\\u0b32\\u0b33\\u0b35-\\u0b39\\u0b3d\\u0b5c\\u0b5d\\u0b5f-\\u0b61\\u0b71\\u0b83\\u0b85-\\u0b8a\\u0b8e-\\u0b90\\u0b92-\\u0b95\\u0b99\\u0b9a\\u0b9c\\u0b9e\\u0b9f\\u0ba3\\u0ba4\\u0ba8-\\u0baa\\u0bae-\\u0bb9\\u0bd0\\u0c05-\\u0c0c\\u0c0e-\\u0c10\\u0c12-\\u0c28\\u0c2a-\\u0c33\\u0c35-\\u0c39\\u0c3d\\u0c58\\u0c59\\u0c60\\u0c61\\u0c85-\\u0c8c\\u0c8e-\\u0c90\\u0c92-\\u0ca8\\u0caa-\\u0cb3\\u0cb5-\\u0cb9\\u0cbd\\u0cde\\u0ce0\\u0ce1\\u0cf1\\u0cf2\\u0d05-\\u0d0c\\u0d0e-\\u0d10\\u0d12-\\u0d3a\\u0d3d\\u0d4e\\u0d60\\u0d61\\u0d7a-\\u0d7f\\u0d85-\\u0d96\\u0d9a-\\u0db1\\u0db3-\\u0dbb\\u0dbd\\u0dc0-\\u0dc6\\u0e01-\\u0e30\\u0e32\\u0e33\\u0e40-\\u0e46\\u0e81\\u0e82\\u0e84\\u0e87\\u0e88\\u0e8a\\u0e8d\\u0e94-\\u0e97\\u0e99-\\u0e9f\\u0ea1-\\u0ea3\\u0ea5\\u0ea7\\u0eaa\\u0eab\\u0ead-\\u0eb0\\u0eb2\\u0eb3\\u0ebd\\u0ec0-\\u0ec4\\u0ec6\\u0edc-\\u0edf\\u0f00\\u0f40-\\u0f47\\u0f49-\\u0f6c\\u0f88-\\u0f8c\\u1000-\\u102a\\u103f\\u1050-\\u1055\\u105a-\\u105d\\u1061\\u1065\\u1066\\u106e-\\u1070\\u1075-\\u1081\\u108e\\u10a0-\\u10c5\\u10c7\\u10cd\\u10d0-\\u10fa\\u10fc-\\u1248\\u124a-\\u124d\\u1250-\\u1256\\u1258\\u125a-\\u125d\\u1260-\\u1288\\u128a-\\u128d\\u1290-\\u12b0\\u12b2-\\u12b5\\u12b8-\\u12be\\u12c0\\u12c2-\\u12c5\\u12c8-\\u12d6\\u12d8-\\u1310\\u1312-\\u1315\\u1318-\\u135a\\u1380-\\u138f\\u13a0-\\u13f4\\u1401-\\u166c\\u166f-\\u167f\\u1681-\\u169a\\u16a0-\\u16ea\\u16ee-\\u16f0\\u1700-\\u170c\\u170e-\\u1711\\u1720-\\u1731\\u1740-\\u1751\\u1760-\\u176c\\u176e-\\u1770\\u1780-\\u17b3\\u17d7\\u17dc\\u1820-\\u1877\\u1880-\\u18a8\\u18aa\\u18b0-\\u18f5\\u1900-\\u191c\\u1950-\\u196d\\u1970-\\u1974\\u1980-\\u19ab\\u19c1-\\u19c7\\u1a00-\\u1a16\\u1a20-\\u1a54\\u1aa7\\u1b05-\\u1b33\\u1b45-\\u1b4b\\u1b83-\\u1ba0\\u1bae\\u1baf\\u1bba-\\u1be5\\u1c00-\\u1c23\\u1c4d-\\u1c4f\\u1c5a-\\u1c7d\\u1ce9-\\u1cec\\u1cee-\\u1cf1\\u1cf5\\u1cf6\\u1d00-\\u1dbf\\u1e00-\\u1f15\\u1f18-\\u1f1d\\u1f20-\\u1f45\\u1f48-\\u1f4d\\u1f50-\\u1f57\\u1f59\\u1f5b\\u1f5d\\u1f5f-\\u1f7d\\u1f80-\\u1fb4\\u1fb6-\\u1fbc\\u1fbe\\u1fc2-\\u1fc4\\u1fc6-\\u1fcc\\u1fd0-\\u1fd3\\u1fd6-\\u1fdb\\u1fe0-\\u1fec\\u1ff2-\\u1ff4\\u1ff6-\\u1ffc\\u2071\\u207f\\u2090-\\u209c\\u2102\\u2107\\u210a-\\u2113\\u2115\\u2119-\\u211d\\u2124\\u2126\\u2128\\u212a-\\u212d\\u212f-\\u2139\\u213c-\\u213f\\u2145-\\u2149\\u214e\\u2160-\\u2188\\u2c00-\\u2c2e\\u2c30-\\u2c5e\\u2c60-\\u2ce4\\u2ceb-\\u2cee\\u2cf2\\u2cf3\\u2d00-\\u2d25\\u2d27\\u2d2d\\u2d30-\\u2d67\\u2d6f\\u2d80-\\u2d96\\u2da0-\\u2da6\\u2da8-\\u2dae\\u2db0-\\u2db6\\u2db8-\\u2dbe\\u2dc0-\\u2dc6\\u2dc8-\\u2dce\\u2dd0-\\u2dd6\\u2dd8-\\u2dde\\u2e2f\\u3005-\\u3007\\u3021-\\u3029\\u3031-\\u3035\\u3038-\\u303c\\u3041-\\u3096\\u309d-\\u309f\\u30a1-\\u30fa\\u30fc-\\u30ff\\u3105-\\u312d\\u3131-\\u318e\\u31a0-\\u31ba\\u31f0-\\u31ff\\u3400-\\u4db5\\u4e00-\\u9fcc\\ua000-\\ua48c\\ua4d0-\\ua4fd\\ua500-\\ua60c\\ua610-\\ua61f\\ua62a\\ua62b\\ua640-\\ua66e\\ua67f-\\ua697\\ua6a0-\\ua6ef\\ua717-\\ua71f\\ua722-\\ua788\\ua78b-\\ua78e\\ua790-\\ua793\\ua7a0-\\ua7aa\\ua7f8-\\ua801\\ua803-\\ua805\\ua807-\\ua80a\\ua80c-\\ua822\\ua840-\\ua873\\ua882-\\ua8b3\\ua8f2-\\ua8f7\\ua8fb\\ua90a-\\ua925\\ua930-\\ua946\\ua960-\\ua97c\\ua984-\\ua9b2\\ua9cf\\uaa00-\\uaa28\\uaa40-\\uaa42\\uaa44-\\uaa4b\\uaa60-\\uaa76\\uaa7a\\uaa80-\\uaaaf\\uaab1\\uaab5\\uaab6\\uaab9-\\uaabd\\uaac0\\uaac2\\uaadb-\\uaadd\\uaae0-\\uaaea\\uaaf2-\\uaaf4\\uab01-\\uab06\\uab09-\\uab0e\\uab11-\\uab16\\uab20-\\uab26\\uab28-\\uab2e\\uabc0-\\uabe2\\uac00-\\ud7a3\\ud7b0-\\ud7c6\\ud7cb-\\ud7fb\\uf900-\\ufa6d\\ufa70-\\ufad9\\ufb00-\\ufb06\\ufb13-\\ufb17\\ufb1d\\ufb1f-\\ufb28\\ufb2a-\\ufb36\\ufb38-\\ufb3c\\ufb3e\\ufb40\\ufb41\\ufb43\\ufb44\\ufb46-\\ufbb1\\ufbd3-\\ufd3d\\ufd50-\\ufd8f\\ufd92-\\ufdc7\\ufdf0-\\ufdfb\\ufe70-\\ufe74\\ufe76-\\ufefc\\uff21-\\uff3a\\uff41-\\uff5a\\uff66-\\uffbe\\uffc2-\\uffc7\\uffca-\\uffcf\\uffd2-\\uffd7\\uffda-\\uffdc", r = "\\u0300-\\u036f\\u0483-\\u0487\\u0591-\\u05bd\\u05bf\\u05c1\\u05c2\\u05c4\\u05c5\\u05c7\\u0610-\\u061a\\u0620-\\u0649\\u0672-\\u06d3\\u06e7-\\u06e8\\u06fb-\\u06fc\\u0730-\\u074a\\u0800-\\u0814\\u081b-\\u0823\\u0825-\\u0827\\u0829-\\u082d\\u0840-\\u0857\\u08e4-\\u08fe\\u0900-\\u0903\\u093a-\\u093c\\u093e-\\u094f\\u0951-\\u0957\\u0962-\\u0963\\u0966-\\u096f\\u0981-\\u0983\\u09bc\\u09be-\\u09c4\\u09c7\\u09c8\\u09d7\\u09df-\\u09e0\\u0a01-\\u0a03\\u0a3c\\u0a3e-\\u0a42\\u0a47\\u0a48\\u0a4b-\\u0a4d\\u0a51\\u0a66-\\u0a71\\u0a75\\u0a81-\\u0a83\\u0abc\\u0abe-\\u0ac5\\u0ac7-\\u0ac9\\u0acb-\\u0acd\\u0ae2-\\u0ae3\\u0ae6-\\u0aef\\u0b01-\\u0b03\\u0b3c\\u0b3e-\\u0b44\\u0b47\\u0b48\\u0b4b-\\u0b4d\\u0b56\\u0b57\\u0b5f-\\u0b60\\u0b66-\\u0b6f\\u0b82\\u0bbe-\\u0bc2\\u0bc6-\\u0bc8\\u0bca-\\u0bcd\\u0bd7\\u0be6-\\u0bef\\u0c01-\\u0c03\\u0c46-\\u0c48\\u0c4a-\\u0c4d\\u0c55\\u0c56\\u0c62-\\u0c63\\u0c66-\\u0c6f\\u0c82\\u0c83\\u0cbc\\u0cbe-\\u0cc4\\u0cc6-\\u0cc8\\u0cca-\\u0ccd\\u0cd5\\u0cd6\\u0ce2-\\u0ce3\\u0ce6-\\u0cef\\u0d02\\u0d03\\u0d46-\\u0d48\\u0d57\\u0d62-\\u0d63\\u0d66-\\u0d6f\\u0d82\\u0d83\\u0dca\\u0dcf-\\u0dd4\\u0dd6\\u0dd8-\\u0ddf\\u0df2\\u0df3\\u0e34-\\u0e3a\\u0e40-\\u0e45\\u0e50-\\u0e59\\u0eb4-\\u0eb9\\u0ec8-\\u0ecd\\u0ed0-\\u0ed9\\u0f18\\u0f19\\u0f20-\\u0f29\\u0f35\\u0f37\\u0f39\\u0f41-\\u0f47\\u0f71-\\u0f84\\u0f86-\\u0f87\\u0f8d-\\u0f97\\u0f99-\\u0fbc\\u0fc6\\u1000-\\u1029\\u1040-\\u1049\\u1067-\\u106d\\u1071-\\u1074\\u1082-\\u108d\\u108f-\\u109d\\u135d-\\u135f\\u170e-\\u1710\\u1720-\\u1730\\u1740-\\u1750\\u1772\\u1773\\u1780-\\u17b2\\u17dd\\u17e0-\\u17e9\\u180b-\\u180d\\u1810-\\u1819\\u1920-\\u192b\\u1930-\\u193b\\u1951-\\u196d\\u19b0-\\u19c0\\u19c8-\\u19c9\\u19d0-\\u19d9\\u1a00-\\u1a15\\u1a20-\\u1a53\\u1a60-\\u1a7c\\u1a7f-\\u1a89\\u1a90-\\u1a99\\u1b46-\\u1b4b\\u1b50-\\u1b59\\u1b6b-\\u1b73\\u1bb0-\\u1bb9\\u1be6-\\u1bf3\\u1c00-\\u1c22\\u1c40-\\u1c49\\u1c5b-\\u1c7d\\u1cd0-\\u1cd2\\u1d00-\\u1dbe\\u1e01-\\u1f15\\u200c\\u200d\\u203f\\u2040\\u2054\\u20d0-\\u20dc\\u20e1\\u20e5-\\u20f0\\u2d81-\\u2d96\\u2de0-\\u2dff\\u3021-\\u3028\\u3099\\u309a\\ua640-\\ua66d\\ua674-\\ua67d\\ua69f\\ua6f0-\\ua6f1\\ua7f8-\\ua800\\ua806\\ua80b\\ua823-\\ua827\\ua880-\\ua881\\ua8b4-\\ua8c4\\ua8d0-\\ua8d9\\ua8f3-\\ua8f7\\ua900-\\ua909\\ua926-\\ua92d\\ua930-\\ua945\\ua980-\\ua983\\ua9b3-\\ua9c0\\uaa00-\\uaa27\\uaa40-\\uaa41\\uaa4c-\\uaa4d\\uaa50-\\uaa59\\uaa7b\\uaae0-\\uaae9\\uaaf2-\\uaaf3\\uabc0-\\uabe1\\uabec\\uabed\\uabf0-\\uabf9\\ufb20-\\ufb28\\ufe00-\\ufe0f\\ufe20-\\ufe26\\ufe33\\ufe34\\ufe4d-\\ufe4f\\uff10-\\uff19\\uff3f", i = "(?:\\\\u[0-9a-fA-F]{4}|[\\x23\\x24\\x40\\x41-\\x5a\\x5f\\x61-\\x7a" + n + "])";
		e.identifier = RegExp(i + "(?:\\\\u[0-9a-fA-F]{4}|[" + t + n + r + "])*", "g"), e.identifierStart = RegExp(i), e.identifierMatch = RegExp("(?:\\\\u[0-9a-fA-F]{4}|[" + t + n + r + "])+"), e.newline = /[\n\r\u2028\u2029]/, e.lineBreak = RegExp("\r\n|" + e.newline.source), e.allLineBreaks = new RegExp(e.lineBreak.source, "g");
	})(on)), on;
}
var ln = {}, Z = {}, un;
function dn() {
	if (un) return Z;
	function e(e, n) {
		this.raw_options = t(e, n), this.disabled = this._get_boolean("disabled"), this.eol = this._get_characters("eol", "auto"), this.end_with_newline = this._get_boolean("end_with_newline"), this.indent_size = this._get_number("indent_size", 4), this.indent_char = this._get_characters("indent_char", " "), this.indent_level = this._get_number("indent_level"), this.preserve_newlines = this._get_boolean("preserve_newlines", !0), this.max_preserve_newlines = this._get_number("max_preserve_newlines", 32786), this.preserve_newlines || (this.max_preserve_newlines = 0), this.indent_with_tabs = this._get_boolean("indent_with_tabs", this.indent_char === "	"), this.indent_with_tabs && (this.indent_char = "	", this.indent_size === 1 && (this.indent_size = 4)), this.wrap_line_length = this._get_number("wrap_line_length", this._get_number("max_char")), this.indent_empty_lines = this._get_boolean("indent_empty_lines"), this.templating = this._get_selection_list("templating", [
			"auto",
			"none",
			"django",
			"erb",
			"handlebars",
			"php",
			"smarty"
		], ["auto"]);
	}
	function t(e, t) {
		var r = {};
		for (var i in e = n(e)) i !== t && (r[i] = e[i]);
		if (t && e[t]) for (i in e[t]) r[i] = e[t][i];
		return r;
	}
	function n(e) {
		var t = {}, n;
		for (n in e) {
			var r = n.replace(/-/g, "_");
			t[r] = e[n];
		}
		return t;
	}
	return un = 1, e.prototype._get_array = function(e, t) {
		var n = this.raw_options[e], r = t || [];
		return typeof n == "object" ? n !== null && typeof n.concat == "function" && (r = n.concat()) : typeof n == "string" && (r = n.split(/[^a-zA-Z0-9_\/\-]+/)), r;
	}, e.prototype._get_boolean = function(e, t) {
		var n = this.raw_options[e];
		return n === void 0 ? !!t : !!n;
	}, e.prototype._get_characters = function(e, t) {
		var n = this.raw_options[e], r = t || "";
		return typeof n == "string" && (r = n.replace(/\\r/, "\r").replace(/\\n/, "\n").replace(/\\t/, "	")), r;
	}, e.prototype._get_number = function(e, t) {
		var n = this.raw_options[e];
		t = parseInt(t, 10), isNaN(t) && (t = 0);
		var r = parseInt(n, 10);
		return isNaN(r) && (r = t), r;
	}, e.prototype._get_selection = function(e, t, n) {
		var r = this._get_selection_list(e, t, n);
		if (r.length !== 1) throw Error("Invalid Option Value: The option '" + e + "' can only be one of the following values:\n" + t + "\nYou passed in: '" + this.raw_options[e] + "'");
		return r[0];
	}, e.prototype._get_selection_list = function(e, t, n) {
		if (!t || t.length === 0) throw Error("Selection list cannot be empty.");
		if (n ||= [t[0]], !this._is_valid_selection(n, t)) throw Error("Invalid Default Value!");
		var r = this._get_array(e, n);
		if (!this._is_valid_selection(r, t)) throw Error("Invalid Option Value: The option '" + e + "' can contain only the following values:\n" + t + "\nYou passed in: '" + this.raw_options[e] + "'");
		return r;
	}, e.prototype._is_valid_selection = function(e, t) {
		return e.length && t.length && !e.some(function(e) {
			return t.indexOf(e) === -1;
		});
	}, Z.Options = e, Z.normalizeOpts = n, Z.mergeOpts = t, Z;
}
var er;
function tr() {
	if (er) return ln;
	er = 1;
	var e = dn().Options, t = [
		"before-newline",
		"after-newline",
		"preserve-newline"
	];
	function n(n) {
		e.call(this, n, "js");
		var r = this.raw_options.brace_style || null;
		r === "expand-strict" ? this.raw_options.brace_style = "expand" : r === "collapse-preserve-inline" ? this.raw_options.brace_style = "collapse,preserve-inline" : this.raw_options.braces_on_own_line !== void 0 && (this.raw_options.brace_style = this.raw_options.braces_on_own_line ? "expand" : "collapse");
		var i = this._get_selection_list("brace_style", [
			"collapse",
			"expand",
			"end-expand",
			"none",
			"preserve-inline"
		]);
		this.brace_preserve_inline = !1, this.brace_style = "collapse";
		for (var a = 0; a < i.length; a++) i[a] === "preserve-inline" ? this.brace_preserve_inline = !0 : this.brace_style = i[a];
		this.unindent_chained_methods = this._get_boolean("unindent_chained_methods"), this.break_chained_methods = this._get_boolean("break_chained_methods"), this.space_in_paren = this._get_boolean("space_in_paren"), this.space_in_empty_paren = this._get_boolean("space_in_empty_paren"), this.jslint_happy = this._get_boolean("jslint_happy"), this.space_after_anon_function = this._get_boolean("space_after_anon_function"), this.space_after_named_function = this._get_boolean("space_after_named_function"), this.keep_array_indentation = this._get_boolean("keep_array_indentation"), this.space_before_conditional = this._get_boolean("space_before_conditional", !0), this.unescape_strings = this._get_boolean("unescape_strings"), this.e4x = this._get_boolean("e4x"), this.comma_first = this._get_boolean("comma_first"), this.operator_position = this._get_selection("operator_position", t), this.test_output_raw = this._get_boolean("test_output_raw"), this.jslint_happy && (this.space_after_anon_function = !0);
	}
	return n.prototype = new e(), ln.Options = n, ln;
}
var Q = {}, nr = {}, rr;
function ir() {
	if (rr) return nr;
	rr = 1;
	var e = RegExp.prototype.hasOwnProperty("sticky");
	function t(e) {
		this.__input = e || "", this.__input_length = this.__input.length, this.__position = 0;
	}
	return t.prototype.restart = function() {
		this.__position = 0;
	}, t.prototype.back = function() {
		this.__position > 0 && --this.__position;
	}, t.prototype.hasNext = function() {
		return this.__position < this.__input_length;
	}, t.prototype.next = function() {
		var e = null;
		return this.hasNext() && (e = this.__input.charAt(this.__position), this.__position += 1), e;
	}, t.prototype.peek = function(e) {
		var t = null;
		return e ||= 0, (e += this.__position) >= 0 && e < this.__input_length && (t = this.__input.charAt(e)), t;
	}, t.prototype.__match = function(t, n) {
		t.lastIndex = n;
		var r = t.exec(this.__input);
		return r && !(e && t.sticky) && r.index !== n && (r = null), r;
	}, t.prototype.test = function(e, t) {
		return t ||= 0, (t += this.__position) >= 0 && t < this.__input_length && !!this.__match(e, t);
	}, t.prototype.testChar = function(e, t) {
		var n = this.peek(t);
		return e.lastIndex = 0, n !== null && e.test(n);
	}, t.prototype.match = function(e) {
		var t = this.__match(e, this.__position);
		return t ? this.__position += t[0].length : t = null, t;
	}, t.prototype.read = function(e, t, n) {
		var r = "", i;
		return e && (i = this.match(e)) && (r += i[0]), t && (i || !e) && (r += this.readUntil(t, n)), r;
	}, t.prototype.readUntil = function(e, t) {
		var n = "", r = this.__position;
		e.lastIndex = this.__position;
		var i = e.exec(this.__input);
		return i ? (r = i.index, t && (r += i[0].length)) : r = this.__input_length, n = this.__input.substring(this.__position, r), this.__position = r, n;
	}, t.prototype.readUntilAfter = function(e) {
		return this.readUntil(e, !0);
	}, t.prototype.get_regexp = function(t, n) {
		var r = null, i = "g";
		return n && e && (i = "y"), typeof t == "string" && t !== "" ? r = new RegExp(t, i) : t && (r = new RegExp(t.source, i)), r;
	}, t.prototype.get_literal_regexp = function(e) {
		return RegExp(e.replace(/[-\/\\^$*+?.()|[\]{}]/g, "\\$&"));
	}, t.prototype.peekUntilAfter = function(e) {
		var t = this.__position, n = this.readUntilAfter(e);
		return this.__position = t, n;
	}, t.prototype.lookBack = function(e) {
		var t = this.__position - 1;
		return t >= e.length && this.__input.substring(t - e.length, t).toLowerCase() === e;
	}, nr.InputScanner = t, nr;
}
var ar = {}, or = {}, sr, cr = {}, lr = {}, ur;
function dr() {
	if (ur) return lr;
	function e(e, t) {
		this._input = e, this._starting_pattern = null, this._match_pattern = null, this._until_pattern = null, this._until_after = !1, t && (this._starting_pattern = this._input.get_regexp(t._starting_pattern, !0), this._match_pattern = this._input.get_regexp(t._match_pattern, !0), this._until_pattern = this._input.get_regexp(t._until_pattern), this._until_after = t._until_after);
	}
	return ur = 1, e.prototype.read = function() {
		var e = this._input.read(this._starting_pattern);
		return (!this._starting_pattern || e) && (e += this._input.read(this._match_pattern, this._until_pattern, this._until_after)), e;
	}, e.prototype.read_match = function() {
		return this._input.match(this._match_pattern);
	}, e.prototype.until_after = function(e) {
		var t = this._create();
		return t._until_after = !0, t._until_pattern = this._input.get_regexp(e), t._update(), t;
	}, e.prototype.until = function(e) {
		var t = this._create();
		return t._until_after = !1, t._until_pattern = this._input.get_regexp(e), t._update(), t;
	}, e.prototype.starting_with = function(e) {
		var t = this._create();
		return t._starting_pattern = this._input.get_regexp(e, !0), t._update(), t;
	}, e.prototype.matching = function(e) {
		var t = this._create();
		return t._match_pattern = this._input.get_regexp(e, !0), t._update(), t;
	}, e.prototype._create = function() {
		return new e(this._input, this);
	}, e.prototype._update = function() {}, lr.Pattern = e, lr;
}
var ei, ti;
function ni() {
	if (ti) return ar;
	ti = 1;
	var e = ir().InputScanner, t = an().Token, n = function() {
		if (sr) return or;
		function e(e) {
			this.__tokens = [], this.__tokens_length = this.__tokens.length, this.__position = 0, this.__parent_token = e;
		}
		return sr = 1, e.prototype.restart = function() {
			this.__position = 0;
		}, e.prototype.isEmpty = function() {
			return this.__tokens_length === 0;
		}, e.prototype.hasNext = function() {
			return this.__position < this.__tokens_length;
		}, e.prototype.next = function() {
			var e = null;
			return this.hasNext() && (e = this.__tokens[this.__position], this.__position += 1), e;
		}, e.prototype.peek = function(e) {
			var t = null;
			return e ||= 0, (e += this.__position) >= 0 && e < this.__tokens_length && (t = this.__tokens[e]), t;
		}, e.prototype.add = function(e) {
			this.__parent_token && (e.parent = this.__parent_token), this.__tokens.push(e), this.__tokens_length += 1;
		}, or.TokenStream = e, or;
	}().TokenStream, r = function() {
		if (ei) return cr;
		ei = 1;
		var e = dr().Pattern;
		function t(t, n) {
			e.call(this, t, n), n ? this._line_regexp = this._input.get_regexp(n._line_regexp) : this.__set_whitespace_patterns("", ""), this.newline_count = 0, this.whitespace_before_token = "";
		}
		return t.prototype = new e(), t.prototype.__set_whitespace_patterns = function(e, t) {
			e += "\\t ", t += "\\n\\r", this._match_pattern = this._input.get_regexp("[" + e + t + "]+", !0), this._newline_regexp = this._input.get_regexp("\\r\\n|[" + t + "]");
		}, t.prototype.read = function() {
			this.newline_count = 0, this.whitespace_before_token = "";
			var e = this._input.read(this._match_pattern);
			if (e === " ") this.whitespace_before_token = " ";
			else if (e) {
				var t = this.__split(this._newline_regexp, e);
				this.newline_count = t.length - 1, this.whitespace_before_token = t[this.newline_count];
			}
			return e;
		}, t.prototype.matching = function(e, t) {
			var n = this._create();
			return n.__set_whitespace_patterns(e, t), n._update(), n;
		}, t.prototype._create = function() {
			return new t(this._input, this);
		}, t.prototype.__split = function(e, t) {
			e.lastIndex = 0;
			for (var n = 0, r = [], i = e.exec(t); i;) r.push(t.substring(n, i.index)), n = i.index + i[0].length, i = e.exec(t);
			return n < t.length ? r.push(t.substring(n, t.length)) : r.push(""), r;
		}, cr.WhitespacePattern = t, cr;
	}().WhitespacePattern, i = {
		START: "TK_START",
		RAW: "TK_RAW",
		EOF: "TK_EOF"
	}, a = function(t, n) {
		this._input = new e(t), this._options = n || {}, this.__tokens = null, this._patterns = {}, this._patterns.whitespace = new r(this._input);
	};
	return a.prototype.tokenize = function() {
		this._input.restart(), this.__tokens = new n(), this._reset();
		for (var e, r = new t(i.START, ""), a = null, o = [], s = new n(); r.type !== i.EOF;) {
			for (e = this._get_next_token(r, a); this._is_comment(e);) s.add(e), e = this._get_next_token(r, a);
			s.isEmpty() || (e.comments_before = s, s = new n()), e.parent = a, this._is_opening(e) ? (o.push(a), a = e) : a && this._is_closing(e, a) && (e.opened = a, a.closed = e, a = o.pop(), e.parent = a), e.previous = r, r.next = e, this.__tokens.add(e), r = e;
		}
		return this.__tokens;
	}, a.prototype._is_first_token = function() {
		return this.__tokens.isEmpty();
	}, a.prototype._reset = function() {}, a.prototype._get_next_token = function(e, t) {
		this._readWhitespace();
		var n = this._input.read(/.+/g);
		return n ? this._create_token(i.RAW, n) : this._create_token(i.EOF, "");
	}, a.prototype._is_comment = function(e) {
		return !1;
	}, a.prototype._is_opening = function(e) {
		return !1;
	}, a.prototype._is_closing = function(e, t) {
		return !1;
	}, a.prototype._create_token = function(e, n) {
		return new t(e, n, this._patterns.whitespace.newline_count, this._patterns.whitespace.whitespace_before_token);
	}, a.prototype._readWhitespace = function() {
		return this._patterns.whitespace.read();
	}, ar.Tokenizer = a, ar.TOKEN = i, ar;
}
var ri = {}, ii;
function ai() {
	if (ii) return ri;
	function e(e, t) {
		e = typeof e == "string" ? e : e.source, t = typeof t == "string" ? t : t.source, this.__directives_block_pattern = RegExp(e + " beautify( \\w+[:]\\w+)+ " + t, "g"), this.__directive_pattern = / (\w+)[:](\w+)/g, this.__directives_end_ignore_pattern = RegExp(e + "\\sbeautify\\signore:end\\s" + t, "g");
	}
	return ii = 1, e.prototype.get_directives = function(e) {
		if (!e.match(this.__directives_block_pattern)) return null;
		var t = {};
		this.__directive_pattern.lastIndex = 0;
		for (var n = this.__directive_pattern.exec(e); n;) t[n[1]] = n[2], n = this.__directive_pattern.exec(e);
		return t;
	}, e.prototype.readIgnored = function(e) {
		return e.readUntilAfter(this.__directives_end_ignore_pattern);
	}, ri.Directives = e, ri;
}
var oi = {}, si;
function ci() {
	if (si) return oi;
	si = 1;
	var e = dr().Pattern, t = {
		django: !1,
		erb: !1,
		handlebars: !1,
		php: !1,
		smarty: !1
	};
	function n(n, r) {
		e.call(this, n, r), this.__template_pattern = null, this._disabled = Object.assign({}, t), this._excluded = Object.assign({}, t), r && (this.__template_pattern = this._input.get_regexp(r.__template_pattern), this._excluded = Object.assign(this._excluded, r._excluded), this._disabled = Object.assign(this._disabled, r._disabled));
		var i = new e(n);
		this.__patterns = {
			handlebars_comment: i.starting_with(/{{!--/).until_after(/--}}/),
			handlebars_unescaped: i.starting_with(/{{{/).until_after(/}}}/),
			handlebars: i.starting_with(/{{/).until_after(/}}/),
			php: i.starting_with(/<\?(?:[= ]|php)/).until_after(/\?>/),
			erb: i.starting_with(/<%[^%]/).until_after(/[^%]%>/),
			django: i.starting_with(/{%/).until_after(/%}/),
			django_value: i.starting_with(/{{/).until_after(/}}/),
			django_comment: i.starting_with(/{#/).until_after(/#}/),
			smarty: i.starting_with(/{(?=[^}{\s\n])/).until_after(/[^\s\n]}/),
			smarty_comment: i.starting_with(/{\*/).until_after(/\*}/),
			smarty_literal: i.starting_with(/{literal}/).until_after(/{\/literal}/)
		};
	}
	return n.prototype = new e(), n.prototype._create = function() {
		return new n(this._input, this);
	}, n.prototype._update = function() {
		this.__set_templated_pattern();
	}, n.prototype.disable = function(e) {
		var t = this._create();
		return t._disabled[e] = !0, t._update(), t;
	}, n.prototype.read_options = function(e) {
		var n = this._create();
		for (var r in t) n._disabled[r] = e.templating.indexOf(r) === -1;
		return n._update(), n;
	}, n.prototype.exclude = function(e) {
		var t = this._create();
		return t._excluded[e] = !0, t._update(), t;
	}, n.prototype.read = function() {
		var e = "";
		e = this._match_pattern ? this._input.read(this._starting_pattern) : this._input.read(this._starting_pattern, this.__template_pattern);
		for (var t = this._read_template(); t;) this._match_pattern ? t += this._input.read(this._match_pattern) : t += this._input.readUntil(this.__template_pattern), e += t, t = this._read_template();
		return this._until_after && (e += this._input.readUntilAfter(this._until_pattern)), e;
	}, n.prototype.__set_templated_pattern = function() {
		var e = [];
		this._disabled.php || e.push(this.__patterns.php._starting_pattern.source), this._disabled.handlebars || e.push(this.__patterns.handlebars._starting_pattern.source), this._disabled.erb || e.push(this.__patterns.erb._starting_pattern.source), this._disabled.django || (e.push(this.__patterns.django._starting_pattern.source), e.push(this.__patterns.django_value._starting_pattern.source), e.push(this.__patterns.django_comment._starting_pattern.source)), this._disabled.smarty || e.push(this.__patterns.smarty._starting_pattern.source), this._until_pattern && e.push(this._until_pattern.source), this.__template_pattern = this._input.get_regexp("(?:" + e.join("|") + ")");
	}, n.prototype._read_template = function() {
		var e = "", t = this._input.peek();
		if (t === "<") {
			var n = this._input.peek(1);
			!this._disabled.php && !this._excluded.php && n === "?" && (e ||= this.__patterns.php.read()), !this._disabled.erb && !this._excluded.erb && n === "%" && (e ||= this.__patterns.erb.read());
		} else t === "{" && (!this._disabled.handlebars && !this._excluded.handlebars && (e ||= this.__patterns.handlebars_comment.read(), e ||= this.__patterns.handlebars_unescaped.read(), e ||= this.__patterns.handlebars.read()), this._disabled.django || (!this._excluded.django && !this._excluded.handlebars && (e ||= this.__patterns.django_value.read()), this._excluded.django || (e ||= this.__patterns.django_comment.read(), e ||= this.__patterns.django.read())), this._disabled.smarty || this._disabled.django && this._disabled.handlebars && (e ||= this.__patterns.smarty_comment.read(), e ||= this.__patterns.smarty_literal.read(), e ||= this.__patterns.smarty.read()));
		return e;
	}, oi.TemplatablePattern = n, oi;
}
var li;
function ui() {
	if (li) return Q;
	li = 1;
	var e = ir().InputScanner, t = ni().Tokenizer, n = ni().TOKEN, r = ai().Directives, i = cn(), a = dr().Pattern, o = ci().TemplatablePattern;
	function s(e, t) {
		return t.indexOf(e) !== -1;
	}
	var c = {
		START_EXPR: "TK_START_EXPR",
		END_EXPR: "TK_END_EXPR",
		START_BLOCK: "TK_START_BLOCK",
		END_BLOCK: "TK_END_BLOCK",
		WORD: "TK_WORD",
		RESERVED: "TK_RESERVED",
		SEMICOLON: "TK_SEMICOLON",
		STRING: "TK_STRING",
		EQUALS: "TK_EQUALS",
		OPERATOR: "TK_OPERATOR",
		COMMA: "TK_COMMA",
		BLOCK_COMMENT: "TK_BLOCK_COMMENT",
		COMMENT: "TK_COMMENT",
		DOT: "TK_DOT",
		UNKNOWN: "TK_UNKNOWN",
		START: n.START,
		RAW: n.RAW,
		EOF: n.EOF
	}, l = new r(/\/\*/, /\*\//), u = /0[xX][0123456789abcdefABCDEF_]*n?|0[oO][01234567_]*n?|0[bB][01_]*n?|\d[\d_]*n|(?:\.\d[\d_]*|\d[\d_]*\.?[\d_]*)(?:[eE][+-]?[\d_]+)?/, d = /[0-9]/, f = /[^\d\.]/, p = ">>> === !== &&= ??= ||= << && >= ** != == <= >> || ?? |> < / - + > : & % ? ^ | *".split(" "), m = ">>>= ... >>= <<= === >>> !== **= &&= ??= ||= => ^= :: /= << <= == && -= >= >> != -- += ** || ?? ++ %= &= *= |= |> = ! ? > < : / ^ - + * & % ~ |";
	m = m.replace(/[-[\]{}()*+?.,\\^$|#]/g, "\\$&"), m = "\\?\\.(?!\\d) " + m, m = m.replace(/ /g, "|");
	var h = new RegExp(m), g = "continue,try,throw,return,var,let,const,if,switch,case,default,for,while,break,function,import,export".split(","), _ = g.concat([
		"do",
		"in",
		"of",
		"else",
		"get",
		"set",
		"new",
		"catch",
		"finally",
		"typeof",
		"yield",
		"async",
		"await",
		"from",
		"as",
		"class",
		"extends"
	]), v = RegExp("^(?:" + _.join("|") + ")$"), y, b = function(e, n) {
		t.call(this, e, n), this._patterns.whitespace = this._patterns.whitespace.matching("\\u00A0\\u1680\\u180e\\u2000-\\u200a\\u202f\\u205f\\u3000\\ufeff", "\\u2028\\u2029");
		var r = new a(this._input), s = new o(this._input).read_options(this._options);
		this.__patterns = {
			template: s,
			identifier: s.starting_with(i.identifier).matching(i.identifierMatch),
			number: r.matching(u),
			punct: r.matching(h),
			comment: r.starting_with(/\/\//).until(/[\n\r\u2028\u2029]/),
			block_comment: r.starting_with(/\/\*/).until_after(/\*\//),
			html_comment_start: r.matching(/<!--/),
			html_comment_end: r.matching(/-->/),
			include: r.starting_with(/#include/).until_after(i.lineBreak),
			shebang: r.starting_with(/#!/).until_after(i.lineBreak),
			xml: r.matching(/[\s\S]*?<(\/?)([-a-zA-Z:0-9_.]+|{[^}]+?}|!\[CDATA\[[^\]]*?\]\]|)(\s*{[^}]+?}|\s+[-a-zA-Z:0-9_.]+|\s+[-a-zA-Z:0-9_.]+\s*=\s*('[^']*'|"[^"]*"|{([^{}]|{[^}]+?})+?}))*\s*(\/?)\s*>/),
			single_quote: s.until(/['\\\n\r\u2028\u2029]/),
			double_quote: s.until(/["\\\n\r\u2028\u2029]/),
			template_text: s.until(/[`\\$]/),
			template_expression: s.until(/[`}\\]/)
		};
	};
	return b.prototype = new t(), b.prototype._is_comment = function(e) {
		return e.type === c.COMMENT || e.type === c.BLOCK_COMMENT || e.type === c.UNKNOWN;
	}, b.prototype._is_opening = function(e) {
		return e.type === c.START_BLOCK || e.type === c.START_EXPR;
	}, b.prototype._is_closing = function(e, t) {
		return (e.type === c.END_BLOCK || e.type === c.END_EXPR) && t && (e.text === "]" && t.text === "[" || e.text === ")" && t.text === "(" || e.text === "}" && t.text === "{");
	}, b.prototype._reset = function() {
		y = !1;
	}, b.prototype._get_next_token = function(e, t) {
		var n = null;
		this._readWhitespace();
		var r = this._input.peek();
		return r === null ? this._create_token(c.EOF, "") : (n ||= this._read_non_javascript(r), n ||= this._read_string(r), n ||= this._read_pair(r, this._input.peek(1)), n ||= this._read_word(e), n ||= this._read_singles(r), n ||= this._read_comment(r), n ||= this._read_regexp(r, e), n ||= this._read_xml(r, e), n ||= this._read_punctuation(), n ||= this._create_token(c.UNKNOWN, this._input.next()));
	}, b.prototype._read_word = function(e) {
		var t = this.__patterns.identifier.read();
		if (t !== "") return t = t.replace(i.allLineBreaks, "\n"), e.type !== c.DOT && (e.type !== c.RESERVED || e.text !== "set" && e.text !== "get") && v.test(t) ? (t === "in" || t === "of") && (e.type === c.WORD || e.type === c.STRING) ? this._create_token(c.OPERATOR, t) : this._create_token(c.RESERVED, t) : this._create_token(c.WORD, t);
		if ((t = this.__patterns.number.read()) !== "") return this._create_token(c.WORD, t);
	}, b.prototype._read_singles = function(e) {
		var t = null;
		return e === "(" || e === "[" ? t = this._create_token(c.START_EXPR, e) : e === ")" || e === "]" ? t = this._create_token(c.END_EXPR, e) : e === "{" ? t = this._create_token(c.START_BLOCK, e) : e === "}" ? t = this._create_token(c.END_BLOCK, e) : e === ";" ? t = this._create_token(c.SEMICOLON, e) : e === "." && f.test(this._input.peek(1)) ? t = this._create_token(c.DOT, e) : e === "," && (t = this._create_token(c.COMMA, e)), t && this._input.next(), t;
	}, b.prototype._read_pair = function(e, t) {
		var n = null;
		return e === "#" && t === "{" && (n = this._create_token(c.START_BLOCK, e + t)), n && (this._input.next(), this._input.next()), n;
	}, b.prototype._read_punctuation = function() {
		var e = this.__patterns.punct.read();
		if (e !== "") return e === "=" ? this._create_token(c.EQUALS, e) : e === "?." ? this._create_token(c.DOT, e) : this._create_token(c.OPERATOR, e);
	}, b.prototype._read_non_javascript = function(e) {
		var t = "";
		if (e === "#") {
			if (this._is_first_token() && (t = this.__patterns.shebang.read()) || (t = this.__patterns.include.read())) return this._create_token(c.UNKNOWN, t.trim() + "\n");
			e = this._input.next();
			var n = "#";
			if (this._input.hasNext() && this._input.testChar(d)) {
				do
					e = this._input.next(), n += e;
				while (this._input.hasNext() && e !== "#" && e !== "=");
				return e === "#" || (this._input.peek() === "[" && this._input.peek(1) === "]" ? (n += "[]", this._input.next(), this._input.next()) : this._input.peek() === "{" && this._input.peek(1) === "}" && (n += "{}", this._input.next(), this._input.next())), this._create_token(c.WORD, n);
			}
			this._input.back();
		} else if (e === "<" && this._is_first_token()) {
			if (t = this.__patterns.html_comment_start.read()) {
				for (; this._input.hasNext() && !this._input.testChar(i.newline);) t += this._input.next();
				return y = !0, this._create_token(c.COMMENT, t);
			}
		} else if (y && e === "-" && (t = this.__patterns.html_comment_end.read())) return y = !1, this._create_token(c.COMMENT, t);
		return null;
	}, b.prototype._read_comment = function(e) {
		var t = null;
		if (e === "/") {
			var n = "";
			if (this._input.peek(1) === "*") {
				n = this.__patterns.block_comment.read();
				var r = l.get_directives(n);
				r && r.ignore === "start" && (n += l.readIgnored(this._input)), n = n.replace(i.allLineBreaks, "\n"), t = this._create_token(c.BLOCK_COMMENT, n), t.directives = r;
			} else this._input.peek(1) === "/" && (n = this.__patterns.comment.read(), t = this._create_token(c.COMMENT, n));
		}
		return t;
	}, b.prototype._read_string = function(t) {
		if (t === "`" || t === "'" || t === "\"") {
			var n = this._input.next();
			return this.has_char_escapes = !1, n += t === "`" ? this._read_string_recursive("`", !0, "${") : this._read_string_recursive(t), this.has_char_escapes && this._options.unescape_strings && (n = function(t) {
				for (var n = "", r = 0, i = new e(t), a = null; i.hasNext();) if ((a = i.match(/([\s]|[^\\]|\\\\)+/g)) && (n += a[0]), i.peek() === "\\") {
					if (i.next(), i.peek() === "x") a = i.match(/x([0-9A-Fa-f]{2})/g);
					else if (i.peek() === "u") a = i.match(/u([0-9A-Fa-f]{4})/g);
					else {
						n += "\\", i.hasNext() && (n += i.next());
						continue;
					}
					if (!a || (r = parseInt(a[1], 16)) > 126 && r <= 255 && a[0].indexOf("x") === 0) return t;
					if (r >= 0 && r < 32) {
						n += "\\" + a[0];
						continue;
					}
					n += r === 34 || r === 39 || r === 92 ? "\\" + String.fromCharCode(r) : String.fromCharCode(r);
				}
				return n;
			}(n)), this._input.peek() === t && (n += this._input.next()), n = n.replace(i.allLineBreaks, "\n"), this._create_token(c.STRING, n);
		}
		return null;
	}, b.prototype._allow_regexp_or_xml = function(e) {
		return e.type === c.RESERVED && s(e.text, [
			"return",
			"case",
			"throw",
			"else",
			"do",
			"typeof",
			"yield"
		]) || e.type === c.END_EXPR && e.text === ")" && e.opened.previous.type === c.RESERVED && s(e.opened.previous.text, [
			"if",
			"while",
			"for"
		]) || s(e.type, [
			c.COMMENT,
			c.START_EXPR,
			c.START_BLOCK,
			c.START,
			c.END_BLOCK,
			c.OPERATOR,
			c.EQUALS,
			c.EOF,
			c.SEMICOLON,
			c.COMMA
		]);
	}, b.prototype._read_regexp = function(e, t) {
		if (e === "/" && this._allow_regexp_or_xml(t)) {
			for (var n = this._input.next(), r = !1, a = !1; this._input.hasNext() && (r || a || this._input.peek() !== e) && !this._input.testChar(i.newline);) n += this._input.peek(), r ? r = !1 : (r = this._input.peek() === "\\", this._input.peek() === "[" ? a = !0 : this._input.peek() === "]" && (a = !1)), this._input.next();
			return this._input.peek() === e && (n += this._input.next(), n += this._input.read(i.identifier)), this._create_token(c.STRING, n);
		}
		return null;
	}, b.prototype._read_xml = function(e, t) {
		if (this._options.e4x && e === "<" && this._allow_regexp_or_xml(t)) {
			var n = "", r = this.__patterns.xml.read_match();
			if (r) {
				for (var a = r[2].replace(/^{\s+/, "{").replace(/\s+}$/, "}"), o = a.indexOf("{") === 0, s = 0; r;) {
					var l = !!r[1], u = r[2];
					if (!(r[r.length - 1] || u.slice(0, 8) === "![CDATA[") && (u === a || o && u.replace(/^{\s+/, "{").replace(/\s+}$/, "}")) && (l ? --s : ++s), n += r[0], s <= 0) break;
					r = this.__patterns.xml.read_match();
				}
				return r || (n += this._input.match(/[\s\S]*/g)[0]), n = n.replace(i.allLineBreaks, "\n"), this._create_token(c.STRING, n);
			}
		}
		return null;
	}, b.prototype._read_string_recursive = function(e, t, n) {
		var r, a;
		e === "'" ? a = this.__patterns.single_quote : e === "\"" ? a = this.__patterns.double_quote : e === "`" ? a = this.__patterns.template_text : e === "}" && (a = this.__patterns.template_expression);
		for (var o = a.read(), s = ""; this._input.hasNext();) {
			if ((s = this._input.next()) === e || !t && i.newline.test(s)) {
				this._input.back();
				break;
			}
			s === "\\" && this._input.hasNext() ? ((r = this._input.peek()) === "x" || r === "u" ? this.has_char_escapes = !0 : r === "\r" && this._input.peek(1) === "\n" && this._input.next(), s += this._input.next()) : n && (n === "${" && s === "$" && this._input.peek() === "{" && (s += this._input.next()), n === s && (s += e === "`" ? this._read_string_recursive("}", t, "`") : this._read_string_recursive("`", t, "${"), this._input.hasNext() && (s += this._input.next()))), s += a.read(), o += s;
		}
		return o;
	}, Q.Tokenizer = b, Q.TOKEN = c, Q.positionable_operators = p.slice(), Q.line_starters = g.slice(), Q;
}
var di, ea, ta = { exports: {} }, na = {}, ra = {}, ia;
function aa() {
	if (ia) return ra;
	ia = 1;
	var e = dn().Options;
	function t(t) {
		e.call(this, t, "css"), this.selector_separator_newline = this._get_boolean("selector_separator_newline", !0), this.newline_between_rules = this._get_boolean("newline_between_rules", !0);
		var n = this._get_boolean("space_around_selector_separator");
		this.space_around_combinator = this._get_boolean("space_around_combinator") || n;
		var r = this._get_selection_list("brace_style", [
			"collapse",
			"expand",
			"end-expand",
			"none",
			"preserve-inline"
		]);
		this.brace_style = "collapse";
		for (var i = 0; i < r.length; i++) this.brace_style = r[i] === "expand" ? r[i] : "collapse";
	}
	return t.prototype = new e(), ra.Options = t, ra;
}
var oa, sa, ca = { exports: {} }, la = {}, ua = {}, da;
function eo() {
	if (da) return ua;
	da = 1;
	var e = dn().Options;
	function t(t) {
		e.call(this, t, "html"), this.templating.length === 1 && this.templating[0] === "auto" && (this.templating = [
			"django",
			"erb",
			"handlebars",
			"php"
		]), this.indent_inner_html = this._get_boolean("indent_inner_html"), this.indent_body_inner_html = this._get_boolean("indent_body_inner_html", !0), this.indent_head_inner_html = this._get_boolean("indent_head_inner_html", !0), this.indent_handlebars = this._get_boolean("indent_handlebars", !0), this.wrap_attributes = this._get_selection("wrap_attributes", [
			"auto",
			"force",
			"force-aligned",
			"force-expand-multiline",
			"aligned-multiple",
			"preserve",
			"preserve-aligned"
		]), this.wrap_attributes_min_attrs = this._get_number("wrap_attributes_min_attrs", 2), this.wrap_attributes_indent_size = this._get_number("wrap_attributes_indent_size", this.indent_size), this.extra_liners = this._get_array("extra_liners", [
			"head",
			"body",
			"/html"
		]), this.inline = this._get_array("inline", /* @__PURE__ */ "a.abbr.area.audio.b.bdi.bdo.br.button.canvas.cite.code.data.datalist.del.dfn.em.embed.i.iframe.img.input.ins.kbd.keygen.label.map.mark.math.meter.noscript.object.output.progress.q.ruby.s.samp.select.small.span.strong.sub.sup.svg.template.textarea.time.u.var.video.wbr.text.acronym.big.strike.tt".split(".")), this.inline_custom_elements = this._get_boolean("inline_custom_elements", !0), this.void_elements = this._get_array("void_elements", [
			"area",
			"base",
			"br",
			"col",
			"embed",
			"hr",
			"img",
			"input",
			"keygen",
			"link",
			"menuitem",
			"meta",
			"param",
			"source",
			"track",
			"wbr",
			"!doctype",
			"?xml",
			"basefont",
			"isindex"
		]), this.unformatted = this._get_array("unformatted", []), this.content_unformatted = this._get_array("content_unformatted", ["pre", "textarea"]), this.unformatted_content_delimiter = this._get_characters("unformatted_content_delimiter"), this.indent_scripts = this._get_selection("indent_scripts", [
			"normal",
			"keep",
			"separate"
		]);
	}
	return t.prototype = new e(), ua.Options = t, ua;
}
var to = {}, no;
function ro() {
	if (no) return to;
	no = 1;
	var e = ni().Tokenizer, t = ni().TOKEN, n = ai().Directives, r = ci().TemplatablePattern, i = dr().Pattern, a = {
		TAG_OPEN: "TK_TAG_OPEN",
		TAG_CLOSE: "TK_TAG_CLOSE",
		ATTRIBUTE: "TK_ATTRIBUTE",
		EQUALS: "TK_EQUALS",
		VALUE: "TK_VALUE",
		COMMENT: "TK_COMMENT",
		TEXT: "TK_TEXT",
		UNKNOWN: "TK_UNKNOWN",
		START: t.START,
		RAW: t.RAW,
		EOF: t.EOF
	}, o = new n(/<\!--/, /-->/), s = function(t, n) {
		e.call(this, t, n), this._current_tag_name = "";
		var a = new r(this._input).read_options(this._options), o = new i(this._input);
		if (this.__patterns = {
			word: a.until(/[\n\r\t <]/),
			single_quote: a.until_after(/'/),
			double_quote: a.until_after(/"/),
			attribute: a.until(/[\n\r\t =>]|\/>/),
			element_name: a.until(/[\n\r\t >\/]/),
			handlebars_comment: o.starting_with(/{{!--/).until_after(/--}}/),
			handlebars: o.starting_with(/{{/).until_after(/}}/),
			handlebars_open: o.until(/[\n\r\t }]/),
			handlebars_raw_close: o.until(/}}/),
			comment: o.starting_with(/<!--/).until_after(/-->/),
			cdata: o.starting_with(/<!\[CDATA\[/).until_after(/]]>/),
			conditional_comment: o.starting_with(/<!\[/).until_after(/]>/),
			processing: o.starting_with(/<\?/).until_after(/\?>/)
		}, this._options.indent_handlebars && (this.__patterns.word = this.__patterns.word.exclude("handlebars")), this._unformatted_content_delimiter = null, this._options.unformatted_content_delimiter) {
			var s = this._input.get_literal_regexp(this._options.unformatted_content_delimiter);
			this.__patterns.unformatted_content_delimiter = o.matching(s).until_after(s);
		}
	};
	return s.prototype = new e(), s.prototype._is_comment = function(e) {
		return !1;
	}, s.prototype._is_opening = function(e) {
		return e.type === a.TAG_OPEN;
	}, s.prototype._is_closing = function(e, t) {
		return e.type === a.TAG_CLOSE && t && ((e.text === ">" || e.text === "/>") && t.text[0] === "<" || e.text === "}}" && t.text[0] === "{" && t.text[1] === "{");
	}, s.prototype._reset = function() {
		this._current_tag_name = "";
	}, s.prototype._get_next_token = function(e, t) {
		var n = null;
		this._readWhitespace();
		var r = this._input.peek();
		return r === null ? this._create_token(a.EOF, "") : (n ||= this._read_open_handlebars(r, t), n ||= this._read_attribute(r, e, t), n ||= this._read_close(r, t), n ||= this._read_raw_content(r, e, t), n ||= this._read_content_word(r), n ||= this._read_comment_or_cdata(r), n ||= this._read_processing(r), n ||= this._read_open(r, t), n ||= this._create_token(a.UNKNOWN, this._input.next()));
	}, s.prototype._read_comment_or_cdata = function(e) {
		var t = null, n = null, r = null;
		return e === "<" && (this._input.peek(1) === "!" && ((n = this.__patterns.comment.read()) ? (r = o.get_directives(n)) && r.ignore === "start" && (n += o.readIgnored(this._input)) : n = this.__patterns.cdata.read()), n && (t = this._create_token(a.COMMENT, n), t.directives = r)), t;
	}, s.prototype._read_processing = function(e) {
		var t = null, n = null;
		if (e === "<") {
			var r = this._input.peek(1);
			(r === "!" || r === "?") && (n = this.__patterns.conditional_comment.read(), n ||= this.__patterns.processing.read()), n && (t = this._create_token(a.COMMENT, n), t.directives = null);
		}
		return t;
	}, s.prototype._read_open = function(e, t) {
		var n = null, r = null;
		return t || e === "<" && (n = this._input.next(), this._input.peek() === "/" && (n += this._input.next()), n += this.__patterns.element_name.read(), r = this._create_token(a.TAG_OPEN, n)), r;
	}, s.prototype._read_open_handlebars = function(e, t) {
		var n = null, r = null;
		return t || this._options.indent_handlebars && e === "{" && this._input.peek(1) === "{" && (this._input.peek(2) === "!" ? (n = this.__patterns.handlebars_comment.read(), n ||= this.__patterns.handlebars.read(), r = this._create_token(a.COMMENT, n)) : (n = this.__patterns.handlebars_open.read(), r = this._create_token(a.TAG_OPEN, n))), r;
	}, s.prototype._read_close = function(e, t) {
		var n = null, r = null;
		return t && (t.text[0] === "<" && (e === ">" || e === "/" && this._input.peek(1) === ">") ? (n = this._input.next(), e === "/" && (n += this._input.next()), r = this._create_token(a.TAG_CLOSE, n)) : t.text[0] === "{" && e === "}" && this._input.peek(1) === "}" && (this._input.next(), this._input.next(), r = this._create_token(a.TAG_CLOSE, "}}"))), r;
	}, s.prototype._read_attribute = function(e, t, n) {
		var r = null, i = "";
		if (n && n.text[0] === "<") {
			if (e === "=") r = this._create_token(a.EQUALS, this._input.next());
			else if (e === "\"" || e === "'") {
				var o = this._input.next();
				o += e === "\"" ? this.__patterns.double_quote.read() : this.__patterns.single_quote.read(), r = this._create_token(a.VALUE, o);
			} else (i = this.__patterns.attribute.read()) && (r = t.type === a.EQUALS ? this._create_token(a.VALUE, i) : this._create_token(a.ATTRIBUTE, i));
		}
		return r;
	}, s.prototype._is_content_unformatted = function(e) {
		return this._options.void_elements.indexOf(e) === -1 && (this._options.content_unformatted.indexOf(e) !== -1 || this._options.unformatted.indexOf(e) !== -1);
	}, s.prototype._read_raw_content = function(e, t, n) {
		var r = "";
		if (n && n.text[0] === "{") r = this.__patterns.handlebars_raw_close.read();
		else if (t.type === a.TAG_CLOSE && t.opened.text[0] === "<" && t.text[0] !== "/") {
			var i = t.opened.text.substr(1).toLowerCase();
			if (i === "script" || i === "style") {
				var o = this._read_comment_or_cdata(e);
				if (o) return o.type = a.TEXT, o;
				r = this._input.readUntil(RegExp("</" + i + "[\\n\\r\\t ]*?>", "ig"));
			} else this._is_content_unformatted(i) && (r = this._input.readUntil(RegExp("</" + i + "[\\n\\r\\t ]*?>", "ig")));
		}
		return r ? this._create_token(a.TEXT, r) : null;
	}, s.prototype._read_content_word = function(e) {
		var t = "";
		if (this._options.unformatted_content_delimiter && e === this._options.unformatted_content_delimiter[0] && (t = this.__patterns.unformatted_content_delimiter.read()), t ||= this.__patterns.word.read()) return this._create_token(a.TEXT, t);
	}, to.Tokenizer = s, to.TOKEN = a, to;
}
var io, ao, oo;
(function(e) {
	var t = function() {
		if (oo) return X;
		oo = 1;
		var e = function() {
			if (ea) return lt.exports;
			ea = 1;
			var e = function() {
				if (di) return ut;
				di = 1;
				var e = tn().Output, t = an().Token, n = cn(), r = tr().Options, i = ui().Tokenizer, a = ui().line_starters, o = ui().positionable_operators, s = ui().TOKEN;
				function c(e, t) {
					return t.indexOf(e) !== -1;
				}
				function l(e) {
					return e.replace(/^\s+/g, "");
				}
				function u(e, t) {
					return e && e.type === s.RESERVED && e.text === t;
				}
				function d(e, t) {
					return e && e.type === s.RESERVED && c(e.text, t);
				}
				var f = [
					"case",
					"return",
					"do",
					"if",
					"throw",
					"else",
					"await",
					"break",
					"continue",
					"async"
				], p = function(e) {
					for (var t = {}, n = 0; n < e.length; n++) t[e[n].replace(/-/g, "_")] = e[n];
					return t;
				}([
					"before-newline",
					"after-newline",
					"preserve-newline"
				]), m = [p.before_newline, p.preserve_newline], h = {
					BlockStatement: "BlockStatement",
					Statement: "Statement",
					ObjectLiteral: "ObjectLiteral",
					ArrayLiteral: "ArrayLiteral",
					ForInitializer: "ForInitializer",
					Conditional: "Conditional",
					Expression: "Expression"
				};
				function g(e, t) {
					t.multiline_frame || t.mode === h.ForInitializer || t.mode === h.Conditional || e.remove_indent(t.start_line_index);
				}
				function _(e) {
					return e === h.ArrayLiteral;
				}
				function v(e) {
					return c(e, [
						h.Expression,
						h.ForInitializer,
						h.Conditional
					]);
				}
				function y(e, t) {
					for (var n = 0; n < e.length; n++) if (e[n].trim().charAt(0) !== t) return !1;
					return !0;
				}
				function b(e, t) {
					for (var n = 0, r = e.length, i; n < r; n++) if ((i = e[n]) && i.indexOf(t) !== 0) return !1;
					return !0;
				}
				function x(e, t) {
					t ||= {}, this._source_text = e || "", this._output = null, this._tokens = null, this._last_last_text = null, this._flags = null, this._previous_flags = null, this._flag_store = null, this._options = new r(t);
				}
				x.prototype.create_flags = function(e, n) {
					var r = 0;
					return e && (r = e.indentation_level, !this._output.just_added_newline() && e.line_indent_level > r && (r = e.line_indent_level)), {
						mode: n,
						parent: e,
						last_token: e ? e.last_token : new t(s.START_BLOCK, ""),
						last_word: e ? e.last_word : "",
						declaration_statement: !1,
						declaration_assignment: !1,
						multiline_frame: !1,
						inline_frame: !1,
						if_block: !1,
						else_block: !1,
						class_start_block: !1,
						do_block: !1,
						do_while: !1,
						import_block: !1,
						in_case_statement: !1,
						in_case: !1,
						case_body: !1,
						case_block: !1,
						indentation_level: r,
						alignment: 0,
						line_indent_level: e ? e.line_indent_level : r,
						start_line_index: this._output.get_line_number(),
						ternary_depth: 0
					};
				}, x.prototype._reset = function(t) {
					var n = t.match(/^[\t ]*/)[0];
					this._last_last_text = "", this._output = new e(this._options, n), this._output.raw = this._options.test_output_raw, this._flag_store = [], this.set_mode(h.BlockStatement);
					var r = new i(t, this._options);
					return this._tokens = r.tokenize(), t;
				}, x.prototype.beautify = function() {
					if (this._options.disabled) return this._source_text;
					var e = this._reset(this._source_text), t = this._options.eol;
					this._options.eol === "auto" && (t = "\n", e && n.lineBreak.test(e || "") && (t = e.match(n.lineBreak)[0]));
					for (var r = this._tokens.next(); r;) this.handle_token(r), this._last_last_text = this._flags.last_token.text, this._flags.last_token = r, r = this._tokens.next();
					return this._output.get_code(t);
				}, x.prototype.handle_token = function(e, t) {
					e.type === s.START_EXPR ? this.handle_start_expr(e) : e.type === s.END_EXPR ? this.handle_end_expr(e) : e.type === s.START_BLOCK ? this.handle_start_block(e) : e.type === s.END_BLOCK ? this.handle_end_block(e) : e.type === s.WORD || e.type === s.RESERVED ? this.handle_word(e) : e.type === s.SEMICOLON ? this.handle_semicolon(e) : e.type === s.STRING ? this.handle_string(e) : e.type === s.EQUALS ? this.handle_equals(e) : e.type === s.OPERATOR ? this.handle_operator(e) : e.type === s.COMMA ? this.handle_comma(e) : e.type === s.BLOCK_COMMENT ? this.handle_block_comment(e, t) : e.type === s.COMMENT ? this.handle_comment(e, t) : e.type === s.DOT ? this.handle_dot(e) : e.type === s.EOF ? this.handle_eof(e) : (e.type, s.UNKNOWN, this.handle_unknown(e, t));
				}, x.prototype.handle_whitespace_and_comments = function(e, t) {
					var n = e.newlines, r = this._options.keep_array_indentation && _(this._flags.mode);
					if (e.comments_before) for (var i = e.comments_before.next(); i;) this.handle_whitespace_and_comments(i, t), this.handle_token(i, t), i = e.comments_before.next();
					if (r) for (var a = 0; a < n; a += 1) this.print_newline(a > 0, t);
					else if (this._options.max_preserve_newlines && n > this._options.max_preserve_newlines && (n = this._options.max_preserve_newlines), this._options.preserve_newlines && n > 1) {
						this.print_newline(!1, t);
						for (var o = 1; o < n; o += 1) this.print_newline(!0, t);
					}
				};
				var S = [
					"async",
					"break",
					"continue",
					"return",
					"throw",
					"yield"
				];
				return x.prototype.allow_wrap_or_preserved_newline = function(e, t) {
					if (t = t !== void 0 && t, !this._output.just_added_newline()) {
						var n = this._options.preserve_newlines && e.newlines || t;
						if (c(this._flags.last_token.text, o) || c(e.text, o)) {
							var r = c(this._flags.last_token.text, o) && c(this._options.operator_position, m) || c(e.text, o);
							n &&= r;
						}
						if (n) this.print_newline(!1, !0);
						else if (this._options.wrap_line_length) {
							if (d(this._flags.last_token, S)) return;
							this._output.set_wrap_point();
						}
					}
				}, x.prototype.print_newline = function(e, t) {
					if (!t && this._flags.last_token.text !== ";" && this._flags.last_token.text !== "," && this._flags.last_token.text !== "=" && (this._flags.last_token.type !== s.OPERATOR || this._flags.last_token.text === "--" || this._flags.last_token.text === "++")) for (var n = this._tokens.peek(); this._flags.mode === h.Statement && !(this._flags.if_block && u(n, "else")) && !this._flags.do_block;) this.restore_mode();
					this._output.add_new_line(e) && (this._flags.multiline_frame = !0);
				}, x.prototype.print_token_line_indentation = function(e) {
					this._output.just_added_newline() && (this._options.keep_array_indentation && e.newlines && (e.text === "[" || _(this._flags.mode)) ? (this._output.current_line.set_indent(-1), this._output.current_line.push(e.whitespace_before), this._output.space_before_token = !1) : this._output.set_indent(this._flags.indentation_level, this._flags.alignment) && (this._flags.line_indent_level = this._flags.indentation_level));
				}, x.prototype.print_token = function(e) {
					if (this._output.raw) this._output.add_raw_token(e);
					else {
						if (this._options.comma_first && e.previous && e.previous.type === s.COMMA && this._output.just_added_newline() && this._output.previous_line.last() === ",") {
							var t = this._output.previous_line.pop();
							this._output.previous_line.is_empty() && (this._output.previous_line.push(t), this._output.trim(!0), this._output.current_line.pop(), this._output.trim()), this.print_token_line_indentation(e), this._output.add_token(","), this._output.space_before_token = !0;
						}
						this.print_token_line_indentation(e), this._output.non_breaking_space = !0, this._output.add_token(e.text), this._output.previous_token_wrapped && (this._flags.multiline_frame = !0);
					}
				}, x.prototype.indent = function() {
					this._flags.indentation_level += 1, this._output.set_indent(this._flags.indentation_level, this._flags.alignment);
				}, x.prototype.deindent = function() {
					this._flags.indentation_level > 0 && (!this._flags.parent || this._flags.indentation_level > this._flags.parent.indentation_level) && (--this._flags.indentation_level, this._output.set_indent(this._flags.indentation_level, this._flags.alignment));
				}, x.prototype.set_mode = function(e) {
					this._flags ? (this._flag_store.push(this._flags), this._previous_flags = this._flags) : this._previous_flags = this.create_flags(null, e), this._flags = this.create_flags(this._previous_flags, e), this._output.set_indent(this._flags.indentation_level, this._flags.alignment);
				}, x.prototype.restore_mode = function() {
					this._flag_store.length > 0 && (this._previous_flags = this._flags, this._flags = this._flag_store.pop(), this._previous_flags.mode === h.Statement && g(this._output, this._previous_flags), this._output.set_indent(this._flags.indentation_level, this._flags.alignment));
				}, x.prototype.start_of_object_property = function() {
					return this._flags.parent.mode === h.ObjectLiteral && this._flags.mode === h.Statement && (this._flags.last_token.text === ":" && this._flags.ternary_depth === 0 || d(this._flags.last_token, ["get", "set"]));
				}, x.prototype.start_of_statement = function(e) {
					var t = !1;
					return t ||= d(this._flags.last_token, [
						"var",
						"let",
						"const"
					]) && e.type === s.WORD, t ||= u(this._flags.last_token, "do"), t ||= (this._flags.parent.mode !== h.ObjectLiteral || this._flags.mode !== h.Statement) && d(this._flags.last_token, S) && !e.newlines, t ||= u(this._flags.last_token, "else") && !(u(e, "if") && !e.comments_before), t ||= this._flags.last_token.type === s.END_EXPR && (this._previous_flags.mode === h.ForInitializer || this._previous_flags.mode === h.Conditional), t ||= this._flags.last_token.type === s.WORD && this._flags.mode === h.BlockStatement && !this._flags.in_case && e.text !== "--" && e.text !== "++" && this._last_last_text !== "function" && e.type !== s.WORD && e.type !== s.RESERVED, (t ||= this._flags.mode === h.ObjectLiteral && (this._flags.last_token.text === ":" && this._flags.ternary_depth === 0 || d(this._flags.last_token, ["get", "set"]))) ? (this.set_mode(h.Statement), this.indent(), this.handle_whitespace_and_comments(e, !0), this.start_of_object_property() || this.allow_wrap_or_preserved_newline(e, d(e, [
						"do",
						"for",
						"if",
						"while"
					])), !0) : !1;
				}, x.prototype.handle_start_expr = function(e) {
					this.start_of_statement(e) || this.handle_whitespace_and_comments(e);
					var t = h.Expression;
					if (e.text === "[") {
						if (this._flags.last_token.type === s.WORD || this._flags.last_token.text === ")") {
							d(this._flags.last_token, a) && (this._output.space_before_token = !0), this.print_token(e), this.set_mode(t), this.indent(), this._options.space_in_paren && (this._output.space_before_token = !0);
							return;
						}
						t = h.ArrayLiteral, _(this._flags.mode) && (this._flags.last_token.text !== "[" && (this._flags.last_token.text !== "," || this._last_last_text !== "]" && this._last_last_text !== "}") || this._options.keep_array_indentation || this.print_newline()), c(this._flags.last_token.type, [
							s.START_EXPR,
							s.END_EXPR,
							s.WORD,
							s.OPERATOR,
							s.DOT
						]) || (this._output.space_before_token = !0);
					} else {
						if (this._flags.last_token.type === s.RESERVED) this._flags.last_token.text === "for" ? (this._output.space_before_token = this._options.space_before_conditional, t = h.ForInitializer) : c(this._flags.last_token.text, [
							"if",
							"while",
							"switch"
						]) ? (this._output.space_before_token = this._options.space_before_conditional, t = h.Conditional) : c(this._flags.last_word, ["await", "async"]) ? this._output.space_before_token = !0 : this._flags.last_token.text === "import" && e.whitespace_before === "" ? this._output.space_before_token = !1 : (c(this._flags.last_token.text, a) || this._flags.last_token.text === "catch") && (this._output.space_before_token = !0);
						else if (this._flags.last_token.type === s.EQUALS || this._flags.last_token.type === s.OPERATOR) this.start_of_object_property() || this.allow_wrap_or_preserved_newline(e);
						else if (this._flags.last_token.type === s.WORD) {
							this._output.space_before_token = !1;
							var n = this._tokens.peek(-3);
							if (this._options.space_after_named_function && n) {
								var r = this._tokens.peek(-4);
								d(n, ["async", "function"]) || n.text === "*" && d(r, ["async", "function"]) ? this._output.space_before_token = !0 : this._flags.mode === h.ObjectLiteral ? (n.text === "{" || n.text === "," || n.text === "*" && (r.text === "{" || r.text === ",")) && (this._output.space_before_token = !0) : this._flags.parent && this._flags.parent.class_start_block && (this._output.space_before_token = !0);
							}
						} else this.allow_wrap_or_preserved_newline(e);
						(this._flags.last_token.type === s.RESERVED && (this._flags.last_word === "function" || this._flags.last_word === "typeof") || this._flags.last_token.text === "*" && (c(this._last_last_text, ["function", "yield"]) || this._flags.mode === h.ObjectLiteral && c(this._last_last_text, ["{", ","]))) && (this._output.space_before_token = this._options.space_after_anon_function);
					}
					this._flags.last_token.text === ";" || this._flags.last_token.type === s.START_BLOCK ? this.print_newline() : (this._flags.last_token.type === s.END_EXPR || this._flags.last_token.type === s.START_EXPR || this._flags.last_token.type === s.END_BLOCK || this._flags.last_token.text === "." || this._flags.last_token.type === s.COMMA) && this.allow_wrap_or_preserved_newline(e, e.newlines), this.print_token(e), this.set_mode(t), this._options.space_in_paren && (this._output.space_before_token = !0), this.indent();
				}, x.prototype.handle_end_expr = function(e) {
					for (; this._flags.mode === h.Statement;) this.restore_mode();
					this.handle_whitespace_and_comments(e), this._flags.multiline_frame && this.allow_wrap_or_preserved_newline(e, e.text === "]" && _(this._flags.mode) && !this._options.keep_array_indentation), this._options.space_in_paren && (this._flags.last_token.type === s.START_EXPR && !this._options.space_in_empty_paren ? (this._output.trim(), this._output.space_before_token = !1) : this._output.space_before_token = !0), this.deindent(), this.print_token(e), this.restore_mode(), g(this._output, this._previous_flags), this._flags.do_while && this._previous_flags.mode === h.Conditional && (this._previous_flags.mode = h.Expression, this._flags.do_block = !1, this._flags.do_while = !1);
				}, x.prototype.handle_start_block = function(e) {
					this.handle_whitespace_and_comments(e);
					var t = this._tokens.peek(), n = this._tokens.peek(1);
					this._flags.last_word === "switch" && this._flags.last_token.type === s.END_EXPR ? (this.set_mode(h.BlockStatement), this._flags.in_case_statement = !0) : this._flags.case_body ? this.set_mode(h.BlockStatement) : n && (c(n.text, [":", ","]) && c(t.type, [
						s.STRING,
						s.WORD,
						s.RESERVED
					]) || c(t.text, [
						"get",
						"set",
						"..."
					]) && c(n.type, [s.WORD, s.RESERVED])) ? c(this._last_last_text, ["class", "interface"]) && !c(n.text, [":", ","]) ? this.set_mode(h.BlockStatement) : this.set_mode(h.ObjectLiteral) : this._flags.last_token.type === s.OPERATOR && this._flags.last_token.text === "=>" ? this.set_mode(h.BlockStatement) : c(this._flags.last_token.type, [
						s.EQUALS,
						s.START_EXPR,
						s.COMMA,
						s.OPERATOR
					]) || d(this._flags.last_token, [
						"return",
						"throw",
						"import",
						"default"
					]) ? this.set_mode(h.ObjectLiteral) : this.set_mode(h.BlockStatement), this._flags.last_token && d(this._flags.last_token.previous, ["class", "extends"]) && (this._flags.class_start_block = !0);
					var r = !t.comments_before && t.text === "}", i = r && this._flags.last_word === "function" && this._flags.last_token.type === s.END_EXPR;
					if (this._options.brace_preserve_inline) {
						var a = 0, o = null;
						this._flags.inline_frame = !0;
						do
							if (a += 1, (o = this._tokens.peek(a - 1)).newlines) {
								this._flags.inline_frame = !1;
								break;
							}
						while (o.type !== s.EOF && (o.type !== s.END_BLOCK || o.opened !== e));
					}
					(this._options.brace_style === "expand" || this._options.brace_style === "none" && e.newlines) && !this._flags.inline_frame ? this._flags.last_token.type !== s.OPERATOR && (i || this._flags.last_token.type === s.EQUALS || d(this._flags.last_token, f) && this._flags.last_token.text !== "else") ? this._output.space_before_token = !0 : this.print_newline(!1, !0) : (_(this._previous_flags.mode) && (this._flags.last_token.type === s.START_EXPR || this._flags.last_token.type === s.COMMA) && ((this._flags.last_token.type === s.COMMA || this._options.space_in_paren) && (this._output.space_before_token = !0), this._flags.last_token.type === s.COMMA || this._flags.last_token.type === s.START_EXPR && this._flags.inline_frame) && (this.allow_wrap_or_preserved_newline(e), this._previous_flags.multiline_frame = this._previous_flags.multiline_frame || this._flags.multiline_frame, this._flags.multiline_frame = !1), this._flags.last_token.type !== s.OPERATOR && this._flags.last_token.type !== s.START_EXPR && (c(this._flags.last_token.type, [s.START_BLOCK, s.SEMICOLON]) && !this._flags.inline_frame ? this.print_newline() : this._output.space_before_token = !0)), this.print_token(e), this.indent(), !r && !(this._options.brace_preserve_inline && this._flags.inline_frame) && this.print_newline();
				}, x.prototype.handle_end_block = function(e) {
					for (this.handle_whitespace_and_comments(e); this._flags.mode === h.Statement;) this.restore_mode();
					var t = this._flags.last_token.type === s.START_BLOCK;
					this._flags.inline_frame && !t ? this._output.space_before_token = !0 : this._options.brace_style === "expand" ? t || this.print_newline() : t || (_(this._flags.mode) && this._options.keep_array_indentation ? (this._options.keep_array_indentation = !1, this.print_newline(), this._options.keep_array_indentation = !0) : this.print_newline()), this.restore_mode(), this.print_token(e);
				}, x.prototype.handle_word = function(e) {
					if (e.type === s.RESERVED && (c(e.text, ["set", "get"]) && this._flags.mode !== h.ObjectLiteral || e.text === "import" && c(this._tokens.peek().text, ["(", "."]) || c(e.text, ["as", "from"]) && !this._flags.import_block || this._flags.mode === h.ObjectLiteral && this._tokens.peek().text === ":") && (e.type = s.WORD), this.start_of_statement(e) ? d(this._flags.last_token, [
						"var",
						"let",
						"const"
					]) && e.type === s.WORD && (this._flags.declaration_statement = !0) : e.newlines && !v(this._flags.mode) && (this._flags.last_token.type !== s.OPERATOR || this._flags.last_token.text === "--" || this._flags.last_token.text === "++") && this._flags.last_token.type !== s.EQUALS && (this._options.preserve_newlines || !d(this._flags.last_token, [
						"var",
						"let",
						"const",
						"set",
						"get"
					])) ? (this.handle_whitespace_and_comments(e), this.print_newline()) : this.handle_whitespace_and_comments(e), this._flags.do_block && !this._flags.do_while) {
						if (u(e, "while")) {
							this._output.space_before_token = !0, this.print_token(e), this._output.space_before_token = !0, this._flags.do_while = !0;
							return;
						}
						this.print_newline(), this._flags.do_block = !1;
					}
					if (this._flags.if_block) {
						if (!this._flags.else_block && u(e, "else")) this._flags.else_block = !0;
						else {
							for (; this._flags.mode === h.Statement;) this.restore_mode();
							this._flags.if_block = !1, this._flags.else_block = !1;
						}
					}
					if (this._flags.in_case_statement && d(e, ["case", "default"])) this.print_newline(), !this._flags.case_block && (this._flags.case_body || this._options.jslint_happy) && this.deindent(), this._flags.case_body = !1, this.print_token(e), this._flags.in_case = !0;
					else if (this._flags.last_token.type !== s.COMMA && this._flags.last_token.type !== s.START_EXPR && this._flags.last_token.type !== s.EQUALS && this._flags.last_token.type !== s.OPERATOR || this.start_of_object_property() || this.allow_wrap_or_preserved_newline(e), u(e, "function")) (c(this._flags.last_token.text, ["}", ";"]) || this._output.just_added_newline() && !(c(this._flags.last_token.text, [
						"(",
						"[",
						"{",
						":",
						"=",
						","
					]) || this._flags.last_token.type === s.OPERATOR)) && !this._output.just_added_blankline() && !e.comments_before && (this.print_newline(), this.print_newline(!0)), this._flags.last_token.type === s.RESERVED || this._flags.last_token.type === s.WORD ? d(this._flags.last_token, [
						"get",
						"set",
						"new",
						"export"
					]) || d(this._flags.last_token, S) || u(this._flags.last_token, "default") && this._last_last_text === "export" || this._flags.last_token.text === "declare" ? this._output.space_before_token = !0 : this.print_newline() : this._flags.last_token.type === s.OPERATOR || this._flags.last_token.text === "=" ? this._output.space_before_token = !0 : !this._flags.multiline_frame && (v(this._flags.mode) || _(this._flags.mode)) || this.print_newline(), this.print_token(e), this._flags.last_word = e.text;
					else {
						var t = "NONE";
						this._flags.last_token.type === s.END_BLOCK ? this._previous_flags.inline_frame ? t = "SPACE" : d(e, [
							"else",
							"catch",
							"finally",
							"from"
						]) ? this._options.brace_style === "expand" || this._options.brace_style === "end-expand" || this._options.brace_style === "none" && e.newlines ? t = "NEWLINE" : (t = "SPACE", this._output.space_before_token = !0) : t = "NEWLINE" : this._flags.last_token.type === s.SEMICOLON && this._flags.mode === h.BlockStatement ? t = "NEWLINE" : this._flags.last_token.type === s.SEMICOLON && v(this._flags.mode) ? t = "SPACE" : this._flags.last_token.type === s.STRING ? t = "NEWLINE" : this._flags.last_token.type === s.RESERVED || this._flags.last_token.type === s.WORD || this._flags.last_token.text === "*" && (c(this._last_last_text, ["function", "yield"]) || this._flags.mode === h.ObjectLiteral && c(this._last_last_text, ["{", ","])) ? t = "SPACE" : this._flags.last_token.type === s.START_BLOCK ? t = this._flags.inline_frame ? "SPACE" : "NEWLINE" : this._flags.last_token.type === s.END_EXPR && (this._output.space_before_token = !0, t = "NEWLINE"), d(e, a) && this._flags.last_token.text !== ")" && (t = this._flags.inline_frame || this._flags.last_token.text === "else" || this._flags.last_token.text === "export" ? "SPACE" : "NEWLINE"), d(e, [
							"else",
							"catch",
							"finally"
						]) ? (this._flags.last_token.type !== s.END_BLOCK || this._previous_flags.mode !== h.BlockStatement || this._options.brace_style === "expand" || this._options.brace_style === "end-expand" || this._options.brace_style === "none" && e.newlines) && !this._flags.inline_frame ? this.print_newline() : (this._output.trim(!0), this._output.current_line.last() !== "}" && this.print_newline(), this._output.space_before_token = !0) : t === "NEWLINE" ? d(this._flags.last_token, f) || this._flags.last_token.text === "declare" && d(e, [
							"var",
							"let",
							"const"
						]) ? this._output.space_before_token = !0 : this._flags.last_token.type === s.END_EXPR ? d(e, a) && this._flags.last_token.text !== ")" && this.print_newline() : this._flags.last_token.type === s.START_EXPR && d(e, [
							"var",
							"let",
							"const"
						]) || this._flags.last_token.text === ":" || (u(e, "if") && u(e.previous, "else") ? this._output.space_before_token = !0 : this.print_newline()) : this._flags.multiline_frame && _(this._flags.mode) && this._flags.last_token.text === "," && this._last_last_text === "}" ? this.print_newline() : t === "SPACE" && (this._output.space_before_token = !0), e.previous && (e.previous.type === s.WORD || e.previous.type === s.RESERVED) && (this._output.space_before_token = !0), this.print_token(e), this._flags.last_word = e.text, e.type === s.RESERVED && (e.text === "do" ? this._flags.do_block = !0 : e.text === "if" ? this._flags.if_block = !0 : e.text === "import" ? this._flags.import_block = !0 : this._flags.import_block && u(e, "from") && (this._flags.import_block = !1));
					}
				}, x.prototype.handle_semicolon = function(e) {
					this.start_of_statement(e) ? this._output.space_before_token = !1 : this.handle_whitespace_and_comments(e);
					for (var t = this._tokens.peek(); this._flags.mode === h.Statement && !(this._flags.if_block && u(t, "else")) && !this._flags.do_block;) this.restore_mode();
					this._flags.import_block && (this._flags.import_block = !1), this.print_token(e);
				}, x.prototype.handle_string = function(e) {
					e.text.startsWith("`") && e.newlines === 0 && e.whitespace_before === "" && (e.previous.text === ")" || this._flags.last_token.type === s.WORD) || (this.start_of_statement(e) ? this._output.space_before_token = !0 : (this.handle_whitespace_and_comments(e), this._flags.last_token.type === s.RESERVED || this._flags.last_token.type === s.WORD || this._flags.inline_frame ? this._output.space_before_token = !0 : this._flags.last_token.type === s.COMMA || this._flags.last_token.type === s.START_EXPR || this._flags.last_token.type === s.EQUALS || this._flags.last_token.type === s.OPERATOR ? this.start_of_object_property() || this.allow_wrap_or_preserved_newline(e) : e.text.startsWith("`") && this._flags.last_token.type === s.END_EXPR && (e.previous.text === "]" || e.previous.text === ")") && e.newlines === 0 ? this._output.space_before_token = !0 : this.print_newline())), this.print_token(e);
				}, x.prototype.handle_equals = function(e) {
					this.start_of_statement(e) || this.handle_whitespace_and_comments(e), this._flags.declaration_statement && (this._flags.declaration_assignment = !0), this._output.space_before_token = !0, this.print_token(e), this._output.space_before_token = !0;
				}, x.prototype.handle_comma = function(e) {
					this.handle_whitespace_and_comments(e, !0), this.print_token(e), this._output.space_before_token = !0, this._flags.declaration_statement ? (v(this._flags.parent.mode) && (this._flags.declaration_assignment = !1), this._flags.declaration_assignment ? (this._flags.declaration_assignment = !1, this.print_newline(!1, !0)) : this._options.comma_first && this.allow_wrap_or_preserved_newline(e)) : this._flags.mode === h.ObjectLiteral || this._flags.mode === h.Statement && this._flags.parent.mode === h.ObjectLiteral ? (this._flags.mode === h.Statement && this.restore_mode(), this._flags.inline_frame || this.print_newline()) : this._options.comma_first && this.allow_wrap_or_preserved_newline(e);
				}, x.prototype.handle_operator = function(e) {
					var t = e.text === "*" && (d(this._flags.last_token, ["function", "yield"]) || c(this._flags.last_token.type, [
						s.START_BLOCK,
						s.COMMA,
						s.END_BLOCK,
						s.SEMICOLON
					])), n = c(e.text, ["-", "+"]) && (c(this._flags.last_token.type, [
						s.START_BLOCK,
						s.START_EXPR,
						s.EQUALS,
						s.OPERATOR
					]) || c(this._flags.last_token.text, a) || this._flags.last_token.text === ",");
					if (!this.start_of_statement(e)) {
						var r = !t;
						this.handle_whitespace_and_comments(e, r);
					}
					if (e.text === "*" && this._flags.last_token.type === s.DOT) this.print_token(e);
					else if (e.text === "::") this.print_token(e);
					else if (this._flags.last_token.type === s.OPERATOR && c(this._options.operator_position, m) && this.allow_wrap_or_preserved_newline(e), e.text === ":" && this._flags.in_case) this.print_token(e), this._flags.in_case = !1, this._flags.case_body = !0, this._tokens.peek().type === s.START_BLOCK ? (this._flags.case_block = !0, this._output.space_before_token = !0) : (this.indent(), this.print_newline(), this._flags.case_block = !1);
					else {
						var i = !0, l = !0, u = !1;
						if (e.text === ":" ? this._flags.ternary_depth === 0 ? i = !1 : (--this._flags.ternary_depth, u = !0) : e.text === "?" && (this._flags.ternary_depth += 1), !n && !t && this._options.preserve_newlines && c(e.text, o)) {
							var g = e.text === ":", _ = g && u, y = g && !u;
							switch (this._options.operator_position) {
								case p.before_newline:
									this._output.space_before_token = !y, this.print_token(e), (!g || _) && this.allow_wrap_or_preserved_newline(e), this._output.space_before_token = !0;
									return;
								case p.after_newline:
									this._output.space_before_token = !0, !g || _ ? this._tokens.peek().newlines ? this.print_newline(!1, !0) : this.allow_wrap_or_preserved_newline(e) : this._output.space_before_token = !1, this.print_token(e), this._output.space_before_token = !0;
									return;
								case p.preserve_newline:
									y || this.allow_wrap_or_preserved_newline(e), i = !(this._output.just_added_newline() || y), this._output.space_before_token = i, this.print_token(e), this._output.space_before_token = !0;
									return;
							}
						}
						if (t) {
							this.allow_wrap_or_preserved_newline(e), i = !1;
							var b = this._tokens.peek();
							l = b && c(b.type, [s.WORD, s.RESERVED]);
						} else if (e.text === "...") this.allow_wrap_or_preserved_newline(e), i = this._flags.last_token.type === s.START_BLOCK, l = !1;
						else if (c(e.text, [
							"--",
							"++",
							"!",
							"~"
						]) || n) {
							if ((this._flags.last_token.type === s.COMMA || this._flags.last_token.type === s.START_EXPR) && this.allow_wrap_or_preserved_newline(e), l = i = !1, e.newlines && (e.text === "--" || e.text === "++" || e.text === "~")) {
								var x = d(this._flags.last_token, f) && e.newlines;
								x && (this._previous_flags.if_block || this._previous_flags.else_block) && this.restore_mode(), this.print_newline(x, !0);
							}
							this._flags.last_token.text === ";" && v(this._flags.mode) && (i = !0), this._flags.last_token.type === s.RESERVED ? i = !0 : this._flags.last_token.type === s.END_EXPR ? i = this._flags.last_token.text !== "]" || e.text !== "--" && e.text !== "++" : this._flags.last_token.type === s.OPERATOR && (i = c(e.text, [
								"--",
								"-",
								"++",
								"+"
							]) && c(this._flags.last_token.text, [
								"--",
								"-",
								"++",
								"+"
							]), c(e.text, ["+", "-"]) && c(this._flags.last_token.text, ["--", "++"]) && (l = !0)), (this._flags.mode !== h.BlockStatement || this._flags.inline_frame) && this._flags.mode !== h.Statement || this._flags.last_token.text !== "{" && this._flags.last_token.text !== ";" || this.print_newline();
						}
						this._output.space_before_token = this._output.space_before_token || i, this.print_token(e), this._output.space_before_token = l;
					}
				}, x.prototype.handle_block_comment = function(e, t) {
					this._output.raw ? (this._output.add_raw_token(e), e.directives && e.directives.preserve === "end" && (this._output.raw = this._options.test_output_raw)) : e.directives ? (this.print_newline(!1, t), this.print_token(e), e.directives.preserve === "start" && (this._output.raw = !0), this.print_newline(!1, !0)) : !n.newline.test(e.text) && !e.newlines ? (this._output.space_before_token = !0, this.print_token(e), this._output.space_before_token = !0) : this.print_block_commment(e, t);
				}, x.prototype.print_block_commment = function(e, t) {
					var r = function(e) {
						e = e.replace(n.allLineBreaks, "\n");
						for (var t = [], r = e.indexOf("\n"); r !== -1;) t.push(e.substring(0, r)), e = e.substring(r + 1), r = e.indexOf("\n");
						return e.length && t.push(e), t;
					}(e.text), i, a = !1, o = !1, s = e.whitespace_before, c = s.length;
					if (this.print_newline(!1, t), this.print_token_line_indentation(e), this._output.add_token(r[0]), this.print_newline(!1, t), r.length > 1) {
						for (r = r.slice(1), a = y(r, "*"), o = b(r, s), a && (this._flags.alignment = 1), i = 0; i < r.length; i++) a ? (this.print_token_line_indentation(e), this._output.add_token(l(r[i]))) : o && r[i] ? (this.print_token_line_indentation(e), this._output.add_token(r[i].substring(c))) : (this._output.current_line.set_indent(-1), this._output.add_token(r[i])), this.print_newline(!1, t);
						this._flags.alignment = 0;
					}
				}, x.prototype.handle_comment = function(e, t) {
					e.newlines ? this.print_newline(!1, t) : this._output.trim(!0), this._output.space_before_token = !0, this.print_token(e), this.print_newline(!1, t);
				}, x.prototype.handle_dot = function(e) {
					this.start_of_statement(e) || this.handle_whitespace_and_comments(e, !0), this._flags.last_token.text.match("^[0-9]+$") && (this._output.space_before_token = !0), d(this._flags.last_token, f) ? this._output.space_before_token = !1 : this.allow_wrap_or_preserved_newline(e, this._flags.last_token.text === ")" && this._options.break_chained_methods), this._options.unindent_chained_methods && this._output.just_added_newline() && this.deindent(), this.print_token(e);
				}, x.prototype.handle_unknown = function(e, t) {
					this.print_token(e), e.text[e.text.length - 1] === "\n" && this.print_newline(!1, t);
				}, x.prototype.handle_eof = function(e) {
					for (; this._flags.mode === h.Statement;) this.restore_mode();
					this.handle_whitespace_and_comments(e);
				}, ut.Beautifier = x, ut;
			}().Beautifier, t = tr().Options;
			return lt.exports = function(t, n) {
				return new e(t, n).beautify();
			}, lt.exports.defaultOptions = function() {
				return new t();
			}, lt.exports;
		}(), t = function() {
			if (sa) return ta.exports;
			sa = 1;
			var e = function() {
				if (oa) return na;
				oa = 1;
				var e = aa().Options, t = tn().Output, n = ir().InputScanner, r = new (ai()).Directives(/\/\*/, /\*\//), i = /\r\n|[\r\n]/, a = /\r\n|[\r\n]/g, o = /\s/, s = /(?:\s|\n)+/g, c = /\/\*(?:[\s\S]*?)((?:\*\/)|$)/g, l = /\/\/(?:[^\n\r\u2028\u2029]*)/g;
				function u(t, n) {
					this._source_text = t || "", this._options = new e(n), this._ch = null, this._input = null, this.NESTED_AT_RULE = {
						page: !0,
						"font-face": !0,
						keyframes: !0,
						media: !0,
						supports: !0,
						document: !0
					}, this.CONDITIONAL_GROUP_RULE = {
						media: !0,
						supports: !0,
						document: !0
					}, this.NON_SEMICOLON_NEWLINE_PROPERTY = ["grid-template-areas", "grid-template"];
				}
				return u.prototype.eatString = function(e) {
					var t = "";
					for (this._ch = this._input.next(); this._ch;) {
						if (t += this._ch, this._ch === "\\") t += this._input.next();
						else if (e.indexOf(this._ch) !== -1 || this._ch === "\n") break;
						this._ch = this._input.next();
					}
					return t;
				}, u.prototype.eatWhitespace = function(e) {
					for (var t = o.test(this._input.peek()), n = 0; o.test(this._input.peek());) this._ch = this._input.next(), e && this._ch === "\n" && (n === 0 || n < this._options.max_preserve_newlines) && (n++, this._output.add_new_line(!0));
					return t;
				}, u.prototype.foundNestedPseudoClass = function() {
					for (var e = 0, t = 1, n = this._input.peek(t); n;) {
						if (n === "{") return !0;
						if (n === "(") e += 1;
						else if (n === ")") {
							if (e === 0) return !1;
							--e;
						} else if (n === ";" || n === "}") return !1;
						t++, n = this._input.peek(t);
					}
					return !1;
				}, u.prototype.print_string = function(e) {
					this._output.set_indent(this._indentLevel), this._output.non_breaking_space = !0, this._output.add_token(e);
				}, u.prototype.preserveSingleSpace = function(e) {
					e && (this._output.space_before_token = !0);
				}, u.prototype.indent = function() {
					this._indentLevel++;
				}, u.prototype.outdent = function() {
					this._indentLevel > 0 && this._indentLevel--;
				}, u.prototype.beautify = function() {
					if (this._options.disabled) return this._source_text;
					var e = this._source_text, u = this._options.eol;
					u === "auto" && (u = "\n", e && i.test(e || "") && (u = e.match(i)[0])), e = e.replace(a, "\n");
					var d = e.match(/^[\t ]*/)[0];
					this._output = new t(this._options, d), this._input = new n(e), this._indentLevel = 0, this._nestedLevel = 0, this._ch = null;
					for (var f = 0, p = !1, m = !1, h = !1, g = !1, _ = !1, v = this._ch, y = !1, b, x, S; b = this._input.read(s), x = b !== "", S = v, this._ch = this._input.next(), this._ch === "\\" && this._input.hasNext() && (this._ch += this._input.next()), v = this._ch, this._ch;) if (this._ch === "/" && this._input.peek() === "*") {
						this._output.add_new_line(), this._input.back();
						var C = this._input.read(c), w = r.get_directives(C);
						w && w.ignore === "start" && (C += r.readIgnored(this._input)), this.print_string(C), this.eatWhitespace(!0), this._output.add_new_line();
					} else if (this._ch === "/" && this._input.peek() === "/") this._output.space_before_token = !0, this._input.back(), this.print_string(this._input.read(l)), this.eatWhitespace(!0);
					else if (this._ch === "$") {
						this.preserveSingleSpace(x), this.print_string(this._ch);
						var T = this._input.peekUntilAfter(/[: ,;{}()[\]\/='"]/g);
						T.match(/[ :]$/) && (T = this.eatString(": ").replace(/\s$/, ""), this.print_string(T), this._output.space_before_token = !0), T = T.replace(/\s$/, ""), f === 0 && T.indexOf(":") !== -1 && (m = !0, this.indent());
					} else if (this._ch === "@") {
						if (this.preserveSingleSpace(x), this._input.peek() === "{") this.print_string(this._ch + this.eatString("}"));
						else {
							this.print_string(this._ch);
							var E = this._input.peekUntilAfter(/[: ,;{}()[\]\/='"]/g);
							E.match(/[ :]$/) && (E = this.eatString(": ").replace(/\s$/, ""), this.print_string(E), this._output.space_before_token = !0), E = E.replace(/\s$/, ""), f === 0 && E.indexOf(":") !== -1 ? (m = !0, this.indent()) : E in this.NESTED_AT_RULE ? (this._nestedLevel += 1, E in this.CONDITIONAL_GROUP_RULE && (h = !0)) : f === 0 && !m && (g = !0);
						}
					} else if (this._ch === "#" && this._input.peek() === "{") this.preserveSingleSpace(x), this.print_string(this._ch + this.eatString("}"));
					else if (this._ch === "{") m && (m = !1, this.outdent()), g = !1, h ? (h = !1, p = this._indentLevel >= this._nestedLevel) : p = this._indentLevel >= this._nestedLevel - 1, this._options.newline_between_rules && p && this._output.previous_line && this._output.previous_line.item(-1) !== "{" && this._output.ensure_empty_line_above("/", ","), this._output.space_before_token = !0, this._options.brace_style === "expand" ? (this._output.add_new_line(), this.print_string(this._ch), this.indent(), this._output.set_indent(this._indentLevel)) : (S === "(" ? this._output.space_before_token = !1 : S !== "," && this.indent(), this.print_string(this._ch)), this.eatWhitespace(!0), this._output.add_new_line();
					else if (this._ch === "}") this.outdent(), this._output.add_new_line(), S === "{" && this._output.trim(!0), m &&= (this.outdent(), !1), this.print_string(this._ch), p = !1, this._nestedLevel && this._nestedLevel--, this.eatWhitespace(!0), this._output.add_new_line(), this._options.newline_between_rules && !this._output.just_added_blankline() && this._input.peek() !== "}" && this._output.add_new_line(!0), this._input.peek() === ")" && (this._output.trim(!0), this._options.brace_style === "expand" && this._output.add_new_line(!0));
					else if (this._ch === ":") {
						for (var D = 0; D < this.NON_SEMICOLON_NEWLINE_PROPERTY.length; D++) if (this._input.lookBack(this.NON_SEMICOLON_NEWLINE_PROPERTY[D])) {
							y = !0;
							break;
						}
						(p || h) && !(this._input.lookBack("&") || this.foundNestedPseudoClass()) && !this._input.lookBack("(") && !g && f === 0 ? (this.print_string(":"), m || (m = !0, this._output.space_before_token = !0, this.eatWhitespace(!0), this.indent())) : (this._input.lookBack(" ") && (this._output.space_before_token = !0), this._input.peek() === ":" ? (this._ch = this._input.next(), this.print_string("::")) : this.print_string(":"));
					} else if (this._ch === "\"" || this._ch === "'") {
						var ee = S === "\"" || S === "'";
						this.preserveSingleSpace(ee || x), this.print_string(this._ch + this.eatString(this._ch)), this.eatWhitespace(!0);
					} else if (this._ch === ";") y = !1, f === 0 ? (m &&= (this.outdent(), !1), g = !1, this.print_string(this._ch), this.eatWhitespace(!0), this._input.peek() !== "/" && this._output.add_new_line()) : (this.print_string(this._ch), this.eatWhitespace(!0), this._output.space_before_token = !0);
					else if (this._ch === "(") {
						if (this._input.lookBack("url")) this.print_string(this._ch), this.eatWhitespace(), f++, this.indent(), this._ch = this._input.next(), this._ch === ")" || this._ch === "\"" || this._ch === "'" ? this._input.back() : this._ch && (this.print_string(this._ch + this.eatString(")")), f && (f--, this.outdent()));
						else {
							var O = !1;
							this._input.lookBack("with") && (O = !0), this.preserveSingleSpace(x || O), this.print_string(this._ch), m && S === "$" && this._options.selector_separator_newline ? (this._output.add_new_line(), _ = !0) : (this.eatWhitespace(), f++, this.indent());
						}
					} else if (this._ch === ")") f && (f--, this.outdent()), _ && this._input.peek() === ";" && this._options.selector_separator_newline && (_ = !1, this.outdent(), this._output.add_new_line()), this.print_string(this._ch);
					else if (this._ch === ",") this.print_string(this._ch), this.eatWhitespace(!0), this._options.selector_separator_newline && (!m || _) && f === 0 && !g ? this._output.add_new_line() : this._output.space_before_token = !0;
					else if ((this._ch === ">" || this._ch === "+" || this._ch === "~") && !m && f === 0) this._options.space_around_combinator ? (this._output.space_before_token = !0, this.print_string(this._ch), this._output.space_before_token = !0) : (this.print_string(this._ch), this.eatWhitespace(), this._ch && o.test(this._ch) && (this._ch = ""));
					else if (this._ch === "]") this.print_string(this._ch);
					else if (this._ch === "[") this.preserveSingleSpace(x), this.print_string(this._ch);
					else if (this._ch === "=") this.eatWhitespace(), this.print_string("="), o.test(this._ch) && (this._ch = "");
					else if (this._ch === "!" && !this._input.lookBack("\\")) this._output.space_before_token = !0, this.print_string(this._ch);
					else {
						var k = S === "\"" || S === "'";
						this.preserveSingleSpace(k || x), this.print_string(this._ch), !this._output.just_added_newline() && this._input.peek() === "\n" && y && this._output.add_new_line();
					}
					return this._output.get_code(u);
				}, na.Beautifier = u, na;
			}().Beautifier, t = aa().Options;
			return ta.exports = function(t, n) {
				return new e(t, n).beautify();
			}, ta.exports.defaultOptions = function() {
				return new t();
			}, ta.exports;
		}(), n = function() {
			if (ao) return ca.exports;
			ao = 1;
			var e = function() {
				if (io) return la;
				io = 1;
				var e = eo().Options, t = tn().Output, n = ro().Tokenizer, r = ro().TOKEN, i = /\r\n|[\r\n]/, a = /\r\n|[\r\n]/g, o = function(e, n) {
					this.indent_level = 0, this.alignment_size = 0, this.max_preserve_newlines = e.max_preserve_newlines, this.preserve_newlines = e.preserve_newlines, this._output = new t(e, n);
				};
				o.prototype.current_line_has_match = function(e) {
					return this._output.current_line.has_match(e);
				}, o.prototype.set_space_before_token = function(e, t) {
					this._output.space_before_token = e, this._output.non_breaking_space = t;
				}, o.prototype.set_wrap_point = function() {
					this._output.set_indent(this.indent_level, this.alignment_size), this._output.set_wrap_point();
				}, o.prototype.add_raw_token = function(e) {
					this._output.add_raw_token(e);
				}, o.prototype.print_preserved_newlines = function(e) {
					var t = 0;
					e.type !== r.TEXT && e.previous.type !== r.TEXT && (t = +!!e.newlines), this.preserve_newlines && (t = e.newlines < this.max_preserve_newlines + 1 ? e.newlines : this.max_preserve_newlines + 1);
					for (var n = 0; n < t; n++) this.print_newline(n > 0);
					return t !== 0;
				}, o.prototype.traverse_whitespace = function(e) {
					return e.whitespace_before || e.newlines ? (this.print_preserved_newlines(e) || (this._output.space_before_token = !0), !0) : !1;
				}, o.prototype.previous_token_wrapped = function() {
					return this._output.previous_token_wrapped;
				}, o.prototype.print_newline = function(e) {
					this._output.add_new_line(e);
				}, o.prototype.print_token = function(e) {
					e.text && (this._output.set_indent(this.indent_level, this.alignment_size), this._output.add_token(e.text));
				}, o.prototype.indent = function() {
					this.indent_level++;
				}, o.prototype.get_full_indent = function(e) {
					return (e = this.indent_level + (e || 0)) < 1 ? "" : this._output.get_indent_string(e);
				};
				var s = function(e) {
					for (var t = null, n = e.next; n.type !== r.EOF && e.closed !== n;) {
						if (n.type === r.ATTRIBUTE && n.text === "type") {
							n.next && n.next.type === r.EQUALS && n.next.next && n.next.next.type === r.VALUE && (t = n.next.next.text);
							break;
						}
						n = n.next;
					}
					return t;
				}, c = function(e, t) {
					var n = null, r = null;
					return t.closed ? (e === "script" ? n = "text/javascript" : e === "style" && (n = "text/css"), (n = s(t) || n).search("text/css") > -1 ? r = "css" : n.search(/module|((text|application|dojo)\/(x-)?(javascript|ecmascript|jscript|livescript|(ld\+)?json|method|aspect))/) > -1 ? r = "javascript" : n.search(/(text|application|dojo)\/(x-)?(html)/) > -1 ? r = "html" : n.search(/test\/null/) > -1 && (r = "null"), r) : null;
				};
				function l(e, t) {
					return t.indexOf(e) !== -1;
				}
				function u(e, t, n) {
					this.parent = e || null, this.tag = t ? t.tag_name : "", this.indent_level = n || 0, this.parser_token = t || null;
				}
				function d(e) {
					this._printer = e, this._current_frame = null;
				}
				function f(t, n, r, i) {
					this._source_text = t || "", n ||= {}, this._js_beautify = r, this._css_beautify = i, this._tag_stack = null;
					var a = new e(n, "html");
					this._options = a, this._is_wrap_attributes_force = this._options.wrap_attributes.substr(0, 5) === "force", this._is_wrap_attributes_force_expand_multiline = this._options.wrap_attributes === "force-expand-multiline", this._is_wrap_attributes_force_aligned = this._options.wrap_attributes === "force-aligned", this._is_wrap_attributes_aligned_multiple = this._options.wrap_attributes === "aligned-multiple", this._is_wrap_attributes_preserve = this._options.wrap_attributes.substr(0, 8) === "preserve", this._is_wrap_attributes_preserve_aligned = this._options.wrap_attributes === "preserve-aligned";
				}
				d.prototype.get_parser_token = function() {
					return this._current_frame ? this._current_frame.parser_token : null;
				}, d.prototype.record_tag = function(e) {
					var t = new u(this._current_frame, e, this._printer.indent_level);
					this._current_frame = t;
				}, d.prototype._try_pop_frame = function(e) {
					var t = null;
					return e && (t = e.parser_token, this._printer.indent_level = e.indent_level, this._current_frame = e.parent), t;
				}, d.prototype._get_frame = function(e, t) {
					for (var n = this._current_frame; n && e.indexOf(n.tag) === -1;) {
						if (t && t.indexOf(n.tag) !== -1) {
							n = null;
							break;
						}
						n = n.parent;
					}
					return n;
				}, d.prototype.try_pop = function(e, t) {
					var n = this._get_frame([e], t);
					return this._try_pop_frame(n);
				}, d.prototype.indent_to_tag = function(e) {
					var t = this._get_frame(e);
					t && (this._printer.indent_level = t.indent_level);
				}, f.prototype.beautify = function() {
					if (this._options.disabled) return this._source_text;
					var e = this._source_text, t = this._options.eol;
					this._options.eol === "auto" && (t = "\n", e && i.test(e) && (t = e.match(i)[0])), e = e.replace(a, "\n");
					var s = e.match(/^[\t ]*/)[0], c = {
						text: "",
						type: ""
					}, l = new p(), u = new o(this._options, s), f = new n(e, this._options).tokenize();
					this._tag_stack = new d(u);
					for (var m = null, h = f.next(); h.type !== r.EOF;) h.type === r.TAG_OPEN || h.type === r.COMMENT ? l = m = this._handle_tag_open(u, h, l, c, f) : h.type === r.ATTRIBUTE || h.type === r.EQUALS || h.type === r.VALUE || h.type === r.TEXT && !l.tag_complete ? m = this._handle_inside_tag(u, h, l, c) : h.type === r.TAG_CLOSE ? m = this._handle_tag_close(u, h, l) : h.type === r.TEXT ? m = this._handle_text(u, h, l) : u.add_raw_token(h), c = m, h = f.next();
					return u._output.get_code(t);
				}, f.prototype._handle_tag_close = function(e, t, n) {
					var r = {
						text: t.text,
						type: t.type
					};
					return e.alignment_size = 0, n.tag_complete = !0, e.set_space_before_token(t.newlines || t.whitespace_before !== "", !0), n.is_unformatted ? e.add_raw_token(t) : (n.tag_start_char === "<" && (e.set_space_before_token(t.text[0] === "/", !0), this._is_wrap_attributes_force_expand_multiline && n.has_wrapped_attrs && e.print_newline(!1)), e.print_token(t)), n.indent_content && !(n.is_unformatted || n.is_content_unformatted) && (e.indent(), n.indent_content = !1), !n.is_inline_element && !(n.is_unformatted || n.is_content_unformatted) && e.set_wrap_point(), r;
				}, f.prototype._handle_inside_tag = function(e, t, n, i) {
					var a = n.has_wrapped_attrs, o = {
						text: t.text,
						type: t.type
					};
					return e.set_space_before_token(t.newlines || t.whitespace_before !== "", !0), n.is_unformatted ? e.add_raw_token(t) : n.tag_start_char === "{" && t.type === r.TEXT ? e.print_preserved_newlines(t) ? (t.newlines = 0, e.add_raw_token(t)) : e.print_token(t) : (t.type === r.ATTRIBUTE ? e.set_space_before_token(!0) : (t.type === r.EQUALS || t.type === r.VALUE && t.previous.type === r.EQUALS) && e.set_space_before_token(!1), t.type === r.ATTRIBUTE && n.tag_start_char === "<" && ((this._is_wrap_attributes_preserve || this._is_wrap_attributes_preserve_aligned) && (e.traverse_whitespace(t), a ||= t.newlines !== 0), this._is_wrap_attributes_force && n.attr_count >= this._options.wrap_attributes_min_attrs && (i.type !== r.TAG_OPEN || this._is_wrap_attributes_force_expand_multiline) && (e.print_newline(!1), a = !0)), e.print_token(t), a ||= e.previous_token_wrapped(), n.has_wrapped_attrs = a), o;
				}, f.prototype._handle_text = function(e, t, n) {
					var r = {
						text: t.text,
						type: "TK_CONTENT"
					};
					return n.custom_beautifier_name ? this._print_custom_beatifier_text(e, t, n) : n.is_unformatted || n.is_content_unformatted ? e.add_raw_token(t) : (e.traverse_whitespace(t), e.print_token(t)), r;
				}, f.prototype._print_custom_beatifier_text = function(e, t, n) {
					var r = this;
					if (t.text !== "") {
						var i = t.text, a, o = 1, s = "", c = "";
						n.custom_beautifier_name === "javascript" && typeof this._js_beautify == "function" ? a = this._js_beautify : n.custom_beautifier_name === "css" && typeof this._css_beautify == "function" ? a = this._css_beautify : n.custom_beautifier_name === "html" && (a = function(e, t) {
							return new f(e, t, r._js_beautify, r._css_beautify).beautify();
						}), this._options.indent_scripts === "keep" ? o = 0 : this._options.indent_scripts === "separate" && (o = -e.indent_level);
						var l = e.get_full_indent(o);
						if (i = i.replace(/\n[ \t]*$/, ""), n.custom_beautifier_name !== "html" && i[0] === "<" && i.match(/^(<!--|<!\[CDATA\[)/)) {
							var u = /^(<!--[^\n]*|<!\[CDATA\[)(\n?)([ \t\n]*)([\s\S]*)(-->|]]>)$/.exec(i);
							if (!u) {
								e.add_raw_token(t);
								return;
							}
							s = l + u[1] + "\n", i = u[4], u[5] && (c = l + u[5]), i = i.replace(/\n[ \t]*$/, ""), (u[2] || u[3].indexOf("\n") !== -1) && (u = u[3].match(/[ \t]+$/)) && (t.whitespace_before = u[0]);
						}
						if (i) {
							if (a) {
								var d = function() {
									this.eol = "\n";
								};
								d.prototype = this._options.raw_options;
								var p = new d();
								i = a(l + i, p);
							} else {
								var m = t.whitespace_before;
								m && (i = i.replace(RegExp("\n(" + m + ")?", "g"), "\n")), i = l + i.replace(/\n/g, "\n" + l);
							}
						}
						s && (i = i ? s + i + "\n" + c : s + c), e.print_newline(!1), i && (t.text = i, t.whitespace_before = "", t.newlines = 0, e.add_raw_token(t), e.print_newline(!0));
					}
				}, f.prototype._handle_tag_open = function(e, t, n, i, a) {
					var o = this._get_tag_open_token(t);
					if ((n.is_unformatted || n.is_content_unformatted) && !n.is_empty_element && t.type === r.TAG_OPEN && !o.is_start_tag ? (e.add_raw_token(t), o.start_tag_token = this._tag_stack.try_pop(o.tag_name)) : (e.traverse_whitespace(t), this._set_tag_position(e, t, o, n, i), o.is_inline_element || e.set_wrap_point(), e.print_token(t)), o.is_start_tag && this._is_wrap_attributes_force) {
						var s = 0, c;
						do
							(c = a.peek(s)).type === r.ATTRIBUTE && (o.attr_count += 1), s += 1;
						while (c.type !== r.EOF && c.type !== r.TAG_CLOSE);
					}
					return (this._is_wrap_attributes_force_aligned || this._is_wrap_attributes_aligned_multiple || this._is_wrap_attributes_preserve_aligned) && (o.alignment_size = t.text.length + 1), !o.tag_complete && !o.is_unformatted && (e.alignment_size = o.alignment_size), o;
				};
				var p = function(e, t) {
					if (this.parent = e || null, this.text = "", this.type = "TK_TAG_OPEN", this.tag_name = "", this.is_inline_element = !1, this.is_unformatted = !1, this.is_content_unformatted = !1, this.is_empty_element = !1, this.is_start_tag = !1, this.is_end_tag = !1, this.indent_content = !1, this.multiline_content = !1, this.custom_beautifier_name = null, this.start_tag_token = null, this.attr_count = 0, this.has_wrapped_attrs = !1, this.alignment_size = 0, this.tag_complete = !1, this.tag_start_char = "", this.tag_check = "", !t) this.tag_complete = !0;
					else {
						var n;
						this.tag_start_char = t.text[0], this.text = t.text, this.tag_start_char === "<" ? (n = t.text.match(/^<([^\s>]*)/), this.tag_check = n ? n[1] : "") : (n = t.text.match(/^{{~?(?:[\^]|#\*?)?([^\s}]+)/), this.tag_check = n ? n[1] : "", (t.text.startsWith("{{#>") || t.text.startsWith("{{~#>")) && this.tag_check[0] === ">" && (this.tag_check = this.tag_check === ">" && t.next !== null ? t.next.text.split(" ")[0] : t.text.split(">")[1])), this.tag_check = this.tag_check.toLowerCase(), t.type === r.COMMENT && (this.tag_complete = !0), this.is_start_tag = this.tag_check.charAt(0) !== "/", this.tag_name = this.is_start_tag ? this.tag_check : this.tag_check.substr(1), this.is_end_tag = !this.is_start_tag || t.closed && t.closed.text === "/>";
						var i = 2;
						this.tag_start_char === "{" && this.text.length >= 3 && this.text.charAt(2) === "~" && (i = 3), this.is_end_tag = this.is_end_tag || this.tag_start_char === "{" && (this.text.length < 3 || /[^#\^]/.test(this.text.charAt(i)));
					}
				};
				f.prototype._get_tag_open_token = function(e) {
					var t = new p(this._tag_stack.get_parser_token(), e);
					return t.alignment_size = this._options.wrap_attributes_indent_size, t.is_end_tag = t.is_end_tag || l(t.tag_check, this._options.void_elements), t.is_empty_element = t.tag_complete || t.is_start_tag && t.is_end_tag, t.is_unformatted = !t.tag_complete && l(t.tag_check, this._options.unformatted), t.is_content_unformatted = !t.is_empty_element && l(t.tag_check, this._options.content_unformatted), t.is_inline_element = l(t.tag_name, this._options.inline) || this._options.inline_custom_elements && t.tag_name.includes("-") || t.tag_start_char === "{", t;
				}, f.prototype._set_tag_position = function(e, t, n, i, a) {
					if (n.is_empty_element || (n.is_end_tag ? n.start_tag_token = this._tag_stack.try_pop(n.tag_name) : (this._do_optional_end_element(n) && (n.is_inline_element || e.print_newline(!1)), this._tag_stack.record_tag(n), n.tag_name !== "script" && n.tag_name !== "style" || n.is_unformatted || n.is_content_unformatted || (n.custom_beautifier_name = c(n.tag_check, t)))), l(n.tag_check, this._options.extra_liners) && (e.print_newline(!1), e._output.just_added_blankline() || e.print_newline(!0)), n.is_empty_element) n.tag_start_char === "{" && n.tag_check === "else" && (this._tag_stack.indent_to_tag([
						"if",
						"unless",
						"each"
					]), n.indent_content = !0, e.current_line_has_match(/{{#if/) || e.print_newline(!1)), n.tag_name === "!--" && a.type === r.TAG_CLOSE && i.is_end_tag && n.text.indexOf("\n") === -1 || (n.is_inline_element || n.is_unformatted || e.print_newline(!1), this._calcluate_parent_multiline(e, n));
					else if (n.is_end_tag) {
						var o = !1;
						o = n.start_tag_token && n.start_tag_token.multiline_content, o ||= !n.is_inline_element && !(i.is_inline_element || i.is_unformatted) && (a.type !== r.TAG_CLOSE || n.start_tag_token !== i) && a.type !== "TK_CONTENT", (n.is_content_unformatted || n.is_unformatted) && (o = !1), o && e.print_newline(!1);
					} else n.indent_content = !n.custom_beautifier_name, n.tag_start_char === "<" && (n.tag_name === "html" ? n.indent_content = this._options.indent_inner_html : n.tag_name === "head" ? n.indent_content = this._options.indent_head_inner_html : n.tag_name === "body" && (n.indent_content = this._options.indent_body_inner_html)), !(n.is_inline_element || n.is_unformatted) && (a.type !== "TK_CONTENT" || n.is_content_unformatted) && e.print_newline(!1), this._calcluate_parent_multiline(e, n);
				}, f.prototype._calcluate_parent_multiline = function(e, t) {
					t.parent && e._output.just_added_newline() && !((t.is_inline_element || t.is_unformatted) && t.parent.is_inline_element) && (t.parent.multiline_content = !0);
				};
				var m = /* @__PURE__ */ "address.article.aside.blockquote.details.div.dl.fieldset.figcaption.figure.footer.form.h1.h2.h3.h4.h5.h6.header.hr.main.menu.nav.ol.p.pre.section.table.ul".split("."), h = [
					"a",
					"audio",
					"del",
					"ins",
					"map",
					"noscript",
					"video"
				];
				return f.prototype._do_optional_end_element = function(e) {
					var t = null;
					if (!e.is_empty_element && e.is_start_tag && e.parent) {
						if (e.tag_name === "body") t ||= this._tag_stack.try_pop("head");
						else if (e.tag_name === "li") t ||= this._tag_stack.try_pop("li", [
							"ol",
							"ul",
							"menu"
						]);
						else if (e.tag_name === "dd" || e.tag_name === "dt") t ||= this._tag_stack.try_pop("dt", ["dl"]), t ||= this._tag_stack.try_pop("dd", ["dl"]);
						else if (e.parent.tag_name === "p" && m.indexOf(e.tag_name) !== -1) {
							var n = e.parent.parent;
							n && h.indexOf(n.tag_name) !== -1 || (t ||= this._tag_stack.try_pop("p"));
						} else e.tag_name === "rp" || e.tag_name === "rt" ? (t ||= this._tag_stack.try_pop("rt", ["ruby", "rtc"]), t ||= this._tag_stack.try_pop("rp", ["ruby", "rtc"])) : e.tag_name === "optgroup" ? t ||= this._tag_stack.try_pop("optgroup", ["select"]) : e.tag_name === "option" ? t ||= this._tag_stack.try_pop("option", [
							"select",
							"datalist",
							"optgroup"
						]) : e.tag_name === "colgroup" ? t ||= this._tag_stack.try_pop("caption", ["table"]) : e.tag_name === "thead" ? (t ||= this._tag_stack.try_pop("caption", ["table"]), t ||= this._tag_stack.try_pop("colgroup", ["table"])) : e.tag_name === "tbody" || e.tag_name === "tfoot" ? (t ||= this._tag_stack.try_pop("caption", ["table"]), t ||= this._tag_stack.try_pop("colgroup", ["table"]), t ||= this._tag_stack.try_pop("thead", ["table"]), t ||= this._tag_stack.try_pop("tbody", ["table"])) : e.tag_name === "tr" ? (t ||= this._tag_stack.try_pop("caption", ["table"]), t ||= this._tag_stack.try_pop("colgroup", ["table"]), t ||= this._tag_stack.try_pop("tr", [
							"table",
							"thead",
							"tbody",
							"tfoot"
						])) : (e.tag_name === "th" || e.tag_name === "td") && (t ||= this._tag_stack.try_pop("td", [
							"table",
							"thead",
							"tbody",
							"tfoot",
							"tr"
						]), t ||= this._tag_stack.try_pop("th", [
							"table",
							"thead",
							"tbody",
							"tfoot",
							"tr"
						]));
						return e.parent = this._tag_stack.get_parser_token(), t;
					}
				}, la.Beautifier = f, la;
			}().Beautifier, t = eo().Options;
			return ca.exports = function(t, n, r, i) {
				return new e(t, n, r, i).beautify();
			}, ca.exports.defaultOptions = function() {
				return new t();
			}, ca.exports;
		}();
		function r(r, i, a, o) {
			return a ||= e, o ||= t, n(r, i, a, o);
		}
		return r.defaultOptions = n.defaultOptions, X.js = e, X.css = t, X.html = r, X;
	}();
	t.js_beautify = t.js, t.css_beautify = t.css, t.html_beautify = t.html, e.exports = function(e, t, n) {
		var r = function(t, n) {
			return e.js_beautify(t, n);
		};
		return r.js = e.js_beautify, r.css = t.css_beautify, r.html = n.html_beautify, r.js_beautify = e.js_beautify, r.css_beautify = t.css_beautify, r.html_beautify = n.html_beautify, r;
	}(t, t, t);
})(r);
var so = /*@__PURE__*/ function(e) {
	return e && e.__esModule && Object.prototype.hasOwnProperty.call(e, "default") ? e.default : e;
}(r.exports), co = function() {
	function e(e) {
		var t = this;
		this.isDisabled = function() {
			var e = [
				"BUTTON",
				"COMMAND",
				"FIELDSET",
				"KEYGEN",
				"OPTGROUP",
				"OPTION",
				"SELECT",
				"TEXTAREA",
				"INPUT"
			], n = t.attributes().disabled !== void 0, r = q(t.element) && e.includes(t.element.tagName);
			return n && r;
		}, this.wrapperElement = e;
	}
	return Object.defineProperty(e.prototype, "element", {
		get: function() {
			return this.wrapperElement;
		},
		enumerable: !1,
		configurable: !0
	}), e.prototype.findAllDOMElements = function(e) {
		var t = this.getRootNodes().filter(q);
		if (t.length === 0) return [];
		var n = S([], t.filter(function(t) {
			return t.matches(e);
		}), !0);
		return t.forEach(function(t) {
			n.push.apply(n, Array.from(t.querySelectorAll(e)));
		}), n;
	}, e.prototype.find = function(e) {
		if (typeof e == "object" && "ref" in e) {
			var t = this.getCurrentComponent();
			if (!t) return K("DOMWrapper");
			var n = t.refs[e.ref];
			return Array.isArray(n) && (n = n.length ? n[0] : void 0), n instanceof Node ? Y(n) : K("DOMWrapper");
		}
		var r = this.findAll(e);
		return r.length > 0 ? r[0] : K("DOMWrapper");
	}, e.prototype.findComponent = function(e) {
		var t = this.getCurrentComponent();
		if (!t) return K("VueWrapper");
		if (typeof e == "object" && "ref" in e) {
			var n = t.refs[e.ref];
			return Array.isArray(n) && (n = n.length ? n[0] : void 0), n && !(n instanceof HTMLElement) ? st(null, n) : K("VueWrapper");
		}
		return W(t.vnode, e) && this.element.contains(t.vnode.el) ? st(null, t.subTree.component ? t.subTree.component.proxy : t.proxy) : this.findAllComponents(e)[0] ?? K("VueWrapper");
	}, e.prototype.findAllComponents = function(e) {
		var t = this.getCurrentComponent();
		return t ? function(e, t) {
			var n = function(e, t) {
				for (var n = [], r = [e]; r.length;) {
					var i = r.shift();
					G(r, i.children), i.component && G(r, [i.component.subTree]), i.suspense && G(r, [i.suspense.activeBranch]), W(i, t) && !n.includes(i) && n.push(i);
				}
				return n;
			}(e, t);
			return typeof t == "string" && (n = n.filter(function(e) {
				return e.component.parent?.vnode.el !== e.el;
			})), n.map(function(e) {
				return e.component;
			});
		}(t.subTree, e).map(function(e) {
			return e.proxy ? st(null, e.proxy) : Y(e.vnode.el);
		}) : [];
	}, e.prototype.html = function(e) {
		var t = this.getRootNodes().map(function(e) {
			return e instanceof Element ? e.outerHTML : new XMLSerializer().serializeToString(e);
		});
		return e?.raw ? t.join("") : t.map(function(e) {
			return so.html(e, {
				unformatted: [
					"code",
					"pre",
					"em",
					"strong",
					"span"
				],
				indent_inner_html: !0,
				indent_size: 2,
				inline_custom_elements: !1
			});
		}).join("\n");
	}, e.prototype.classes = function(e) {
		var t = q(this.element) ? Array.from(this.element.classList) : [];
		return e ? t.includes(e) : t;
	}, e.prototype.attributes = function(e) {
		var t = {};
		if (q(this.element)) for (var n = Array.from(this.element.attributes), r = 0, i = n; r < i.length; r++) {
			var a = i[r];
			t[a.localName] = a.value;
		}
		return e ? t[e] : t;
	}, e.prototype.text = function() {
		return this.getRootNodes().map(te).join("");
	}, e.prototype.exists = function() {
		return !0;
	}, e.prototype.get = function(e) {
		var t = this.find(e);
		if (t.exists()) return t;
		throw Error(`Unable to get ${e} within: ${this.html()}`);
	}, e.prototype.getComponent = function(e) {
		var t = this.findComponent(e);
		if (t.exists()) return t;
		var n = "Unable to get ";
		throw typeof e == "string" ? n += `component with selector ${e}` : "name" in e ? n += `component with name ${e.name}` : "ref" in e ? n += `component with ref ${e.ref}` : n += "specified component", n += ` within: ${this.html()}`, Error(n);
	}, e.prototype.isVisible = function() {
		return q(this.element) && it(this.element);
	}, e.prototype.trigger = function(e, t) {
		return b(this, void 0, void 0, function() {
			var n;
			return x(this, function(r) {
				if (t && t.target) throw Error("[vue-test-utils]: you cannot set the target value of an event. See the notes section of the docs for more details—https://vue-test-utils.vuejs.org/api/wrapper/trigger.html");
				return this.element && !this.isDisabled() && (n = function(e, t) {
					var n = e.split("."), r = function(e) {
						var t = function(e) {
							var t = e.modifiers, n = e.options, r = n === void 0 ? {} : n, i = e.eventType, a = i === "click", o = function(e, t) {
								for (var n = [], r = [], i = 0; i < e.length; i++) {
									var a = e[i];
									oe.includes(a) || (se.includes(a) || M.includes(a) && t ? r.push(a) : n.push(a));
								}
								return {
									keyModifiers: n,
									systemModifiers: r
								};
							}(t, a), s = o.keyModifiers, c = o.systemModifiers;
							a && (c.includes("right") ? (i = "contextmenu", r.button = 2) : c.includes("middle") && (i = "mouseup", r.button = 1));
							var l = N[i] || {
								eventInterface: "Event",
								cancelable: !0,
								bubbles: !0
							}, u = c.reduce(function(e, t) {
								return e[`${t}Key`] = !0, e;
							}, {}), d = ce[s[0]] || r && (r.keyCode || r.code);
							return {
								eventProperties: y(y(y(y({}, u), r), {
									bubbles: l.bubbles,
									cancelable: l.cancelable,
									keyCode: d,
									code: d
								}), s[0] ? { key: s[0] } : {}),
								meta: l,
								eventType: i
							};
						}(e), n = t.eventProperties, r = t.meta, i = t.eventType, a = r.eventInterface, o = window[a];
						return new (typeof o == "function" ? o : window.Event)(i, n);
					}({
						eventType: n[0],
						modifiers: n.slice(1),
						options: t
					}), i = Object.getPrototypeOf(r);
					return t && Object.keys(t).forEach(function(e) {
						var n = Object.getOwnPropertyDescriptor(i, e);
						n && n.set === void 0 || (r[e] = t[e]);
					}), r;
				}(e, t), n._vts = Date.now() + 1, this.element.dispatchEvent(n)), [2, l()];
			});
		});
	}, e;
}(), lo = function(e) {
	function t(t) {
		var n = this;
		return t ? (n = e.call(this, t) || this, w.plugins.DOMWrapper.extend(n), n) : K("DOMWrapper");
	}
	return v(t, e), t.prototype.getRootNodes = function() {
		return [this.wrapperElement];
	}, t.prototype.getCurrentComponent = function() {
		for (var e = this.element.__vueParentComponent; (e?.parent)?.vnode.el === this.element;) e = e.parent;
		return e;
	}, t.prototype.find = function(t) {
		var n = e.prototype.find.call(this, t);
		return n.exists() && typeof t == "object" && "ref" in t ? this.element.contains(n.element) ? n : K("DOMWrapper") : n;
	}, t.prototype.findAll = function(e) {
		return this.wrapperElement instanceof Element ? Array.from(this.wrapperElement.querySelectorAll(e), Y) : [];
	}, t.prototype.findAllComponents = function(t) {
		var n = this;
		return e.prototype.findAllComponents.call(this, t).filter(function(e) {
			return n.element.contains(e.element);
		});
	}, t.prototype.setChecked = function() {
		return b(this, arguments, void 0, function(e) {
			var t;
			return e === void 0 && (e = !0), x(this, function(n) {
				if (t = this.element, this.attributes().type === "radio" && !e) throw Error("wrapper.setChecked() cannot be called with parameter false on a '<input type=\"radio\" /> element.");
				return e === t.checked ? [2] : (t.checked = e, this.trigger("input"), [2, this.trigger("change")]);
			});
		});
	}, t.prototype.setValue = function(e) {
		var t = this.element, n = t.tagName, r = this.attributes().type;
		if (n === "OPTION") return this.setSelected(), Promise.resolve();
		if (n === "INPUT" && r === "checkbox" || n === "INPUT" && r === "radio") return this.setChecked(e);
		if (n === "SELECT") {
			if (Array.isArray(e)) for (var i = t, a = 0; a < i.options.length; a++) {
				var o = i.options[a];
				o.selected = e.includes(o.value);
			}
			else t.value = e;
			return this.trigger("input"), this.trigger("change");
		}
		if (n === "INPUT" || n === "TEXTAREA") return t.value = e, this.trigger("input"), this.trigger("change");
		throw Error(`wrapper.setValue() cannot be called on ${n}`);
	}, t.prototype.setSelected = function() {
		var e = this.element;
		if (!e.selected) {
			e.selected = !0;
			var n = e.parentElement;
			n.tagName === "OPTGROUP" && (n = n.parentElement);
			var r = new t(n);
			return r.trigger("input"), r.trigger("change");
		}
	}, t;
}(co);
n(J.DOMWrapper, function(e) {
	return new lo(e);
});
function uo(e) {
	if (e.shapeFlag & 1) return [e.el];
	if (e.shapeFlag & 6) return uo(e.component.subTree);
	if (e.shapeFlag & 128) return uo(e.suspense.activeBranch);
	if (e.shapeFlag & 72) {
		var t = [e.el];
		if (e.anchor) for (var n = t[0].nextSibling; n && n.previousSibling !== e.anchor;) t.push(n), n = n.nextSibling;
		return t;
	}
	return e.shapeFlag & 16 ? e.children.flat().flatMap(function(e) {
		return uo(e);
	}).filter(ne) : [];
}
var $ = {}, es = function() {
	var e = j ||= typeof globalThis < "u" ? globalThis : typeof self < "u" ? self : typeof window < "u" ? window : typeof global < "u" ? global : {};
	if (e.__VUE_DEVTOOLS_GLOBAL_HOOK__) {
		var t = e.__VUE_DEVTOOLS_GLOBAL_HOOK__.emit;
		e.__VUE_DEVTOOLS_GLOBAL_HOOK__.emit = function(n) {
			var r = [...arguments].slice(1);
			t.call.apply(t, S([e.__VUE_DEVTOOLS_GLOBAL_HOOK__, n], r, !1)), ts(n, r);
		};
	} else f({ emit: function(e) {
		ts(e, [...arguments].slice(1));
	} }, {});
};
function ts(e, t) {
	e === "component:emit" && (t[0], ns(t[1], t[2], t[3]));
}
var ns = function(e, t, n) {
	for (var r = e; typeof r?.type == "function";) r = r.parent;
	var i = r.uid;
	i in $ || ($[i] = {}), t in $[i] || ($[i][t] = []), $[i][t].push(n);
}, rs = function(e) {
	var t = e.$.uid;
	delete $[t];
}, is = function(e) {
	function t(t, n, r) {
		var i = e.call(this, n?.$el) || this;
		return i.cleanUpCallbacks = [], i.__app = t, i.rootVM = n?.$root, i.componentVM = n && n.$.devtoolsRawSetupState ? function(e, t) {
			return new Proxy(e, {
				get: function(e, n, r) {
					return e.$.exposed && e.$.exposeProxy && n in e.$.exposeProxy ? Reflect.get(e.$.exposeProxy, n, r) : n in t ? Reflect.get(t, n, r) : n in e.$.appContext.config.globalProperties ? Reflect.get(e.$.appContext.config.globalProperties, n, r) : e.$.ctx[n];
				},
				set: function(e, n, r, i) {
					return n in t ? Reflect.set(t, n, r, i) : Reflect.set(e, n, r, i);
				},
				has: function(e, n) {
					return Reflect.has(t, n) || Reflect.has(e, n);
				},
				defineProperty: function(e, n, r) {
					return n in t ? Reflect.defineProperty(t, n, r) : Reflect.defineProperty(e, n, r);
				},
				getOwnPropertyDescriptor: function(e, n) {
					return n in t ? Reflect.getOwnPropertyDescriptor(t, n) : Reflect.getOwnPropertyDescriptor(e, n);
				},
				deleteProperty: function(e, n) {
					return n in t ? Reflect.deleteProperty(t, n) : Reflect.deleteProperty(e, n);
				}
			});
		}(n, n.$.setupState) : n, i.__setProps = r, i.attachNativeEventListener(), w.plugins.VueWrapper.extend(i), i;
	}
	return v(t, e), Object.defineProperty(t.prototype, "hasMultipleRoots", {
		get: function() {
			var e = function(t) {
				if (t.shapeFlag === 16) return !0;
				if (t.shapeFlag & 4 || t.shapeFlag & 2) {
					if (t.component?.subTree) return e(t.component.subTree);
					if (t.shapeFlag & 16) return !0;
				}
				return !1;
			};
			return e(this.vm.$.subTree);
		},
		enumerable: !1,
		configurable: !0
	}), t.prototype.getRootNodes = function() {
		return uo(this.vm.$.vnode);
	}, Object.defineProperty(t.prototype, "parentElement", {
		get: function() {
			return this.vm.$el.parentElement;
		},
		enumerable: !1,
		configurable: !0
	}), t.prototype.getCurrentComponent = function() {
		return this.vm.$;
	}, t.prototype.exists = function() {
		return !this.getCurrentComponent().isUnmounted;
	}, t.prototype.findAll = function(e) {
		return this.findAllDOMElements(e).map(Y);
	}, t.prototype.attachNativeEventListener = function() {
		var e = this.vm;
		if (e) {
			var t = e.$options.emits ? Array.isArray(e.$options.emits) ? e.$options.emits : Object.keys(e.$options.emits) : [], n = this.getRootNodes().filter(function(e) {
				return e instanceof Element;
			});
			if (n.length === 1) for (var r = n[0], i = function(n) {
				if (t.includes(n)) return "continue";
				var i = function() {
					var t = [...arguments];
					ns(e.$, n, t);
				};
				r.addEventListener(n, i), a.cleanUpCallbacks.push(function() {
					r.removeEventListener(n, i);
				});
			}, a = this, o = 0, s = Object.keys(N); o < s.length; o++) i(s[o]);
		}
	}, Object.defineProperty(t.prototype, "element", {
		get: function() {
			return this.hasMultipleRoots ? this.parentElement : this.vm.$el;
		},
		enumerable: !1,
		configurable: !0
	}), Object.defineProperty(t.prototype, "vm", {
		get: function() {
			return this.componentVM;
		},
		enumerable: !1,
		configurable: !0
	}), t.prototype.props = function(e) {
		var t = this.componentVM.$props;
		return e ? t[e] : t;
	}, t.prototype.emitted = function(e) {
		return function(e, t) {
			var n = $[e.$.uid] || {};
			return t ? n ? n[t] : void 0 : n;
		}(this.vm, e);
	}, t.prototype.isVisible = function() {
		return Y(this.element).isVisible();
	}, t.prototype.setData = function(e) {
		return D(this.componentVM.$data, e), l();
	}, t.prototype.setProps = function(e) {
		if (this.vm.$parent !== this.rootVM || !this.__setProps) throw Error("You can only use setProps on your mounted component");
		return this.__setProps(e), l();
	}, t.prototype.setValue = function(e, t) {
		var n = t || "modelValue";
		return this.vm.$emit(`update:${n}`, e), this.vm.$nextTick();
	}, t.prototype.unmount = function() {
		if (!this.__app) throw Error("wrapper.unmount() can only be called by the root wrapper");
		rs(this.vm), this.cleanUpCallbacks.forEach(function(e) {
			return e();
		}), this.cleanUpCallbacks = [], this.__app.unmount();
	}, t;
}(co);
n(J.VueWrapper, function(e, t, n) {
	return new is(e, t, n);
});
function as(e, t) {
	e === void 0 && (e = ""), t === void 0 && (t = C);
	var n = e.trim();
	n && n.startsWith("<template") || (n = `<template #default="params">${n}</template>`);
	var r = h(`<transition>${n}</transition>`, {
		mode: "function",
		prefixIdentifiers: !1
	}).code, i = Function("Vue", r)(t);
	return function(e) {
		e === void 0 && (e = {});
		var t = i(e), n = Object.keys(t.children)[0];
		return t.children[n](e);
	};
}
var os = function(e) {
	return e.__isTeleport;
}, ss = function(e) {
	return e.__isKeepAlive;
}, cs = function(e, t, n) {
	return !!(!n || e.component === t && !n?.parent || e.functional && e.functional === t);
}, ls = function(e) {
	var t = e.rootComponents, n = e.transformers, r = /* @__PURE__ */ new WeakMap();
	return function(e, i) {
		var a = e[0], o = e[1], s = e[2], c = e.slice(3);
		if (!ee(a)) return S([
			a,
			o,
			s
		], c, !0);
		var l = r.get(a);
		if (l && !cs(t, a, i) && !os(a) && !ss(a)) return S([
			l,
			o,
			s
		], c, !0);
		var u = n.reduce(function(e, t) {
			return t(e, i);
		}, a);
		return a !== u && (r.set(a, u), P({
			source: a,
			stub: u
		}), os(a) || ss(a)) ? S([
			u,
			o,
			function() {
				return s;
			}
		], c, !0) : S([
			u,
			o,
			s
		], c, !0);
	};
}, us = function(e) {
	var t = e;
	return Object.keys(t).reduce(function(e, n) {
		var r, i, a;
		return typeof t[n] == "symbol" ? y(y({}, e), (r = {}, r[n] = [t[n]?.toString()], r)) : typeof t[n] == "function" ? y(y({}, e), (i = {}, i[n] = ["[Function]"], i)) : y(y({}, e), (a = {}, a[n] = t[n], a));
	}, {});
}, ds = function(e) {
	return e.replace(/-/, "").toUpperCase();
}, ec = {
	teleport: os,
	"keep-alive": ss,
	transition: function(e) {
		return e === ot || e === I;
	},
	"transition-group": function(e) {
		return e === ct;
	}
}, tc = function(e, t, n, r) {
	var i = e.replace(/(^\w|-\w)/g, ds);
	if (t(n) && (i in r || e in r)) {
		if (e in r && r[e] === !1 || i in r && r[i] === !1) return n;
		if (r[e] === !0 || r[i] === !0) return nc({
			name: e,
			type: n,
			renderStubDefaultSlot: !0
		});
	}
}, nc = function(e) {
	var t = e.name, n = e.type, r = e.renderStubDefaultSlot, i = "anonymous-stub", a = t ? `${z(t)}-stub` : i, c = n && H(n) || {}, l = o({
		name: t || i,
		props: c.props || {},
		model: c.model,
		setup: function(e, t) {
			var n = t.slots;
			return function() {
				var t = us(e);
				return r && n.default ? s(a, t, n.default({})) : s(a, t);
			};
		}
	}), u = n.__asyncLoader;
	return u && u().then(function() {
		P({
			source: n.__asyncResolved,
			stub: l
		});
	}), l;
}, rc = function(e, t) {
	for (var n = 0, r = Object.entries(t); n < r.length; n++) {
		var i = r[n], a = i[0], o = i[1];
		if (B(e, a)) return o;
	}
}, ic = function() {}, ac = function(e, t) {
	return c(e) ? !0 : !E(e) || t.has(e) ? !1 : (t.set(e, !0), Object.values(e).some(function(e) {
		return ac(e, t);
	}));
}, oc = function(e) {
	return ac(e, /* @__PURE__ */ new WeakMap());
}, sc = [
	"attachTo",
	"attrs",
	"data",
	"props",
	"slots",
	"global",
	"shallow"
];
function cc(e, t) {
	var n = H(e), r, i = function(e) {
		e.methods && (console.warn("Passing a `methods` option to mount was deprecated on Vue Test Utils v1, and it won't have any effect on v2. For additional info: https://vue-test-utils.vuejs.org/upgrading-to-v1/#setmethods-and-mountingoptions-methods"), delete e.methods);
		for (var t = y({}, e), n = 0, r = Object.keys(e); n < r.length; n++) {
			var i = r[n];
			sc.includes(i) && delete t[i];
		}
		return t;
	}(t ?? {}), c = {};
	O(n) || et(n) ? (r = o(y({
		compatConfig: {
			MODE: 3,
			INSTANCE_LISTENERS: !1,
			INSTANCE_ATTRS_CLASS_STYLE: !1,
			COMPONENT_FUNCTIONAL: et(n) ? "suppress-warning" : !1
		},
		props: n.props || {},
		setup: function(e, t) {
			var r = t.attrs, i = t.slots;
			return function() {
				return s(n, y(y({}, e), r), i);
			};
		}
	}, i)), c.functional = n) : r = k(n) ? y(y({}, n), i) : n, c.component = r, P({
		source: n,
		stub: r
	});
	function l(e) {
		switch (typeof e) {
			case "function": return e;
			case "object": return function() {
				return s(e);
			};
			case "string": return as(e);
			default: throw Error("Invalid slot received.");
		}
	}
	var f = t?.slots && Object.entries(t.slots).reduce(function(e, t) {
		var n = t[0], r = t[1];
		if (Array.isArray(r)) {
			var i = r.map(l);
			return e[n] = function(e) {
				return i.map(function(t) {
					return t(e);
				});
			}, e;
		}
		return e[n] = l(r), e;
	}, {});
	if (t?.data) {
		var h = t.data();
		if (k(n)) {
			var g = r, _ = n.data || (function() {
				return {};
			});
			g.data = function(e) {
				return y(y({}, _.call(e, e)), h);
			};
		} else throw Error("data() option is not supported on functional and class components");
	}
	var v = "VTU_COMPONENT", b = p({}), x = u({});
	Object.entries(y(y(y(y({}, t?.attrs), t?.propsData), t?.props), { ref: v })).forEach(function(e) {
		var t = e[0], n = e[1];
		oc(n) ? b[t] = n : x[t] = n;
	});
	var C = function(e) {
		e === void 0 && (e = {});
		var t = {}, n = w?.global ?? {};
		T(t, n), T(t, e);
		var r = e.renderStubDefaultSlot ?? (n.renderStubDefaultSlot || w?.renderStubDefaultSlot) ?? !1;
		return w.renderStubDefaultSlot === !0 && console.warn("config.renderStubDefaultSlot is deprecated, use config.global.renderStubDefaultSlot instead"), {
			mixins: S(S([], n.mixins || [], !0), e.mixins || [], !0),
			plugins: S(S([], n.plugins || [], !0), e.plugins || [], !0),
			stubs: t,
			components: y(y({}, n.components), e.components),
			provide: y(y({}, n.provide), e.provide),
			mocks: y(y({}, n.mocks), e.mocks),
			config: function(e, t) {
				return y(y(y({}, e), t), { globalProperties: y(y({}, e?.globalProperties), t?.globalProperties) });
			}(n.config, e.config),
			directives: y(y({}, n.directives), e.directives),
			renderStubDefaultSlot: r
		};
	}(t?.global);
	k(r) && (r.components = y(y({}, r.components), C.components));
	var D = d(null), te = o({
		name: "VTU_ROOT",
		setup: function() {
			var e = {};
			return e[v] = D, e;
		},
		render: function() {
			return s(r, y(y({}, x), b), f);
		}
	}), A = a(te);
	if (es(), C?.mocks) {
		var ne = { beforeCreate: function() {
			var e = this;
			if (e && e.$.setupState.__isScriptSetup) {
				for (var t = 0, n = Object.entries(C.mocks); t < n.length; t++) {
					var r = n[t], i = r[0], a = r[1];
					try {
						this.$.setupState[i] = a;
					} catch {}
				}
				this.$.proxy = new Proxy(this.$.proxy, { get: function(e, t) {
					return t in C.mocks ? C.mocks[t] : e[t];
				} });
			} else for (var o = 0, s = Object.entries(C.mocks); o < s.length; o++) {
				var c = s[o], i = c[0], a = c[1];
				this[i] = a;
			}
		} };
		A.mixin(ne);
	}
	if (C.config) for (var j = 0, oe = Object.entries(C.config); j < oe.length; j++) {
		var se = oe[j], M = se[0], ce = se[1];
		A.config[M] = E(A.config[M]) ? Object.assign(A.config[M], ce) : ce;
	}
	if (C.provide) for (var N = 0, le = Reflect.ownKeys(C.provide); N < le.length; N++) {
		var F = le[N];
		A.provide(F, C.provide[F]);
	}
	if (C.plugins) for (var I = 0, ue = C.plugins; I < ue.length; I++) {
		var L = ue[I];
		Array.isArray(L) ? A.use.apply(A, S([L[0]], L.slice(1), !1)) : A.use(L);
	}
	if (C.mixins) for (var R = 0, de = C.mixins; R < de.length; R++) {
		var ne = de[R];
		A.mixin(ne);
	}
	if (C.components) for (var z = 0, B = Object.keys(C.components); z < B.length; z++) {
		var F = B[z];
		F in C.stubs || A.component(F, C.components[F]);
	}
	if (C.directives) for (var V = 0, U = Object.keys(C.directives); V < U.length; V++) {
		var F = U[V];
		A.directive(F, C.directives[F]);
	}
	if (m(ls({
		rootComponents: c,
		transformers: [function(e) {
			var t = e.rootComponents, n = e.stubs, r = n === void 0 ? {} : n, i = e.shallow, a = i !== void 0 && i, o = e.renderStubDefaultSlot, s = o !== void 0 && o;
			return function(e, n) {
				var i;
				for (var o in ec) {
					var c = tc(o, ec[o], e, r);
					if (c) return c;
				}
				if (cs(t, e, n)) return e;
				var l = tt(n, e), u = nt(n, e), d = null, f = null;
				if (l && (d = rc(l, r)) && (f = l), !d && u && (d = rc(u, r)) && (f = u), ee(d)) {
					var p = H(d), m = O(p) ? p : null;
					P({
						source: e,
						stub: d
					});
					var h = m ? function() {
						var e = [...arguments];
						return m.apply(void 0, e);
					} : y({}, p);
					return h.props = p.props, h;
				}
				if (d === !1) return e;
				if (d === !0 || a) {
					var g = f || l || u;
					return (i = w.plugins).createStubs?.call(i, {
						name: g,
						component: e,
						registerStub: P
					}) ?? nc({
						name: g,
						type: e,
						renderStubDefaultSlot: s
					});
				}
				return e;
			};
		}({
			rootComponents: c,
			stubs: ae(C.stubs),
			shallow: t?.shallow,
			renderStubDefaultSlot: C.renderStubDefaultSlot
		}), function(e) {
			var t = e.directives, n = t === void 0 ? {} : t;
			return Object.keys(n).length === 0 ? function(e) {
				return e;
			} : function(e) {
				if (k(e) && e.directives) {
					var t = Object.keys(e.directives).filter(function(e) {
						return e in n;
					});
					if (!t.length) return e;
					var r = Object.fromEntries(t.map(function(e) {
						var t = n[e];
						return [e, typeof t == "boolean" ? ic : t];
					}));
					return y(y({}, e), { directives: y(y({}, e.directives), r) });
				}
				return e;
			};
		}({ directives: function(e) {
			var t = re(e);
			return Object.fromEntries(Object.entries(t).filter(function(e) {
				var t = e[0], n = e[1];
				return ie(t) && n !== !1;
			}).map(function(e) {
				var t = e[0], n = e[1];
				return [t.substring(1), n];
			}));
		}(C.stubs) })]
	})), C?.stubs) for (var W = 0, rt = Object.keys(ae(C.stubs)); W < rt.length; W++) {
		var G = rt[W];
		A.component(G) || A.component(G, { name: G });
	}
	return {
		app: A,
		props: x,
		componentRef: D
	};
}
var lc = !1, uc = [];
function dc() {
	lc = !1, uc.length = 0;
}
function el(e) {
	if (lc) throw Error("enableAutoUnmount cannot be called more than once");
	lc = !0, e(function() {
		uc.forEach(function(e) {
			e.unmount();
		}), uc.length = 0;
	});
}
function tl(e, t) {
	var n = cc(e, t), r = n.app, i = n.props, a = n.componentRef, o = function(e) {
		for (var t = 0, n = Object.entries(e); t < n.length; t++) {
			var r = n[t], a = r[0];
			i[a] = r[1];
		}
		return d.$nextTick();
	}, s = r.config.errorHandler, c = [];
	r.config.errorHandler = function(e, t, n) {
		return c.push(e), s?.(e, t, n);
	};
	var l = document.createElement("div");
	if (t?.attachTo) {
		var u = void 0;
		if (typeof t.attachTo == "string") {
			if (!(u = document.querySelector(t.attachTo))) throw Error(`Unable to find the element matching the selector ${t.attachTo} given as the \`attachTo\` option`);
		} else u = t.attachTo;
		u.appendChild(l);
	}
	var d = r.mount(l);
	if (c.length) throw c[0];
	r.config.errorHandler = s;
	var f = a.value;
	r.hasOwnProperty || (f.hasOwnProperty = function(e) {
		return Reflect.has(f, e);
	});
	var p = st(r, f, o);
	return function(e) {
		lc && uc.push(e);
	}(p), p;
}
var nl = function(e, t) {
	return tl(e, y(y({}, t), { shallow: !0 }));
};
function rl(e, t) {
	t?.attachTo && console.warn("attachTo option is not available for renderToString");
	var n = cc(e, t).app;
	return g(n);
}
var il = {
	path: "/",
	name: void 0,
	redirectedFrom: void 0,
	params: {},
	query: {},
	hash: "",
	fullPath: "/",
	matched: [],
	meta: {},
	href: "/"
}, al = o({
	name: "RouterLinkStub",
	compatConfig: { MODE: 3 },
	props: {
		to: {
			type: [String, Object],
			required: !0
		},
		custom: {
			type: Boolean,
			default: !1
		}
	},
	render: function() {
		var e = this, t, n = i(function() {
			return il;
		}), r = ((t = this.$slots)?.default)?.call(t, {
			route: n,
			href: i(function() {
				return n.value.href;
			}),
			isActive: i(function() {
				return !1;
			}),
			isExactActive: i(function() {
				return !1;
			}),
			navigate: function() {
				return b(e, void 0, void 0, function() {
					return x(this, function(e) {
						return [2];
					});
				});
			}
		});
		return this.custom ? r : s("a", void 0, r);
	}
}), ol = typeof setImmediate == "function" ? setImmediate : setTimeout;
function sl() {
	return new Promise(function(e) {
		ol(e, 0);
	});
}
export { co as BaseWrapper, lo as DOMWrapper, al as RouterLinkStub, is as VueWrapper, w as config, K as createWrapperError, dc as disableAutoUnmount, el as enableAutoUnmount, sl as flushPromises, tl as mount, rl as renderToString, nl as shallowMount };
