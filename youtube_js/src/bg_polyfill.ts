// Minimal pure-JS DOM and browser environment polyfill for running bgutils-js
// and Google's BotGuard VM inside the single-threaded QuickJS WASM sandbox.

interface ProtoSchema {
  fn: string[];
  str: string[];
  num: string[];
  bool: string[];
  obj: string[];
  nul: string[];
  consts: Record<string, number>;
}

const YOUTUBE_ORIGIN = "https://www.youtube.com";
const YOUTUBE_URL = "https://www.youtube.com/";
const YOUTUBE_DOMAIN = "www.youtube.com";
const BROWSER_USER_AGENT =
  "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const SHORT_TIMER_THRESHOLD_MS = 250;
const BASE64_CHARS =
  "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

const DOM_SCHEMA: Record<string, ProtoSchema> = {
  HTMLImageElement: {
    fn: [],
    str: [
      "alt",
      "src",
      "srcset",
      "sizes",
      "useMap",
      "currentSrc",
      "name",
      "lowsrc",
      "align",
      "longDesc",
      "border",
    ],
    num: [
      "width",
      "height",
      "naturalWidth",
      "naturalHeight",
      "hspace",
      "vspace",
    ],
    bool: ["isMap", "complete"],
    obj: [],
    nul: ["crossOrigin"],
    consts: {},
  },
  HTMLElement: {
    fn: ["click", "attachInternals", "focus", "blur"],
    str: ["title", "lang", "dir", "accessKey", "nonce"],
    num: [
      "headingOffset",
      "offsetTop",
      "offsetLeft",
      "offsetWidth",
      "offsetHeight",
    ],
    bool: ["translate", "headingReset", "hidden", "draggable"],
    obj: ["style", "dataset"],
    nul: [
      "offsetParent",
      "onabort",
      "onauxclick",
      "onbeforeinput",
      "onbeforematch",
      "onbeforetoggle",
      "onblur",
      "oncancel",
      "oncanplay",
      "oncanplaythrough",
      "onchange",
      "onclick",
      "onclose",
      "oncontextlost",
      "oncontextmenu",
      "oncontextrestored",
      "oncopy",
      "oncuechange",
      "oncut",
      "ondblclick",
      "ondrag",
      "ondragend",
      "ondragenter",
      "ondragleave",
      "ondragover",
      "ondragstart",
      "ondrop",
      "ondurationchange",
      "onemptied",
      "onended",
      "onerror",
      "onfocus",
      "onformdata",
      "oninput",
      "oninvalid",
      "onkeydown",
      "onkeypress",
      "onkeyup",
      "onload",
      "onloadeddata",
      "onloadedmetadata",
      "onloadstart",
      "onmousedown",
      "onmouseenter",
      "onmouseleave",
      "onmousemove",
      "onmouseout",
      "onmouseover",
      "onmouseup",
      "onpaste",
      "onpause",
      "onplay",
      "onplaying",
      "onprogress",
      "onratechange",
      "onreset",
      "onresize",
      "onscroll",
      "onscrollend",
      "onsecuritypolicyviolation",
      "onseeked",
      "onseeking",
      "onselect",
      "onslotchange",
      "onstalled",
      "onsubmit",
      "onsuspend",
      "ontimeupdate",
      "ontoggle",
      "onvolumechange",
      "onwaiting",
      "onwebkitanimationend",
      "onwebkitanimationiteration",
      "onwebkitanimationstart",
      "onwebkittransitionend",
      "onwheel",
      "ontouchstart",
      "ontouchend",
      "ontouchmove",
      "ontouchcancel",
      "onpointerover",
      "onpointerenter",
      "onpointerdown",
      "onpointermove",
      "onpointerrawupdate",
      "onpointerup",
      "onpointercancel",
      "onpointerout",
      "onpointerleave",
      "ongotpointercapture",
      "onlostpointercapture",
    ],
    consts: { tabIndex: -1 },
  },
  Element: {
    fn: [
      "hasAttributes",
      "getAttributeNames",
      "getAttribute",
      "getAttributeNS",
      "setAttribute",
      "setAttributeNS",
      "removeAttribute",
      "removeAttributeNS",
      "toggleAttribute",
      "hasAttribute",
      "hasAttributeNS",
      "getAttributeNode",
      "getAttributeNodeNS",
      "setAttributeNode",
      "setAttributeNodeNS",
      "removeAttributeNode",
      "attachShadow",
      "closest",
      "matches",
      "webkitMatchesSelector",
      "getElementsByTagName",
      "getElementsByTagNameNS",
      "getElementsByClassName",
      "insertAdjacentElement",
      "insertAdjacentText",
      "insertAdjacentHTML",
      "getClientRects",
      "getBoundingClientRect",
      "setPointerCapture",
      "releasePointerCapture",
      "hasPointerCapture",
      "before",
      "after",
      "replaceWith",
      "remove",
      "prepend",
      "append",
      "replaceChildren",
      "querySelector",
      "querySelectorAll",
    ],
    str: [
      "namespaceURI",
      "localName",
      "tagName",
      "id",
      "className",
      "slot",
      "outerHTML",
      "innerHTML",
    ],
    num: [
      "scrollTop",
      "scrollLeft",
      "scrollWidth",
      "scrollHeight",
      "clientTop",
      "clientLeft",
      "clientWidth",
      "clientHeight",
      "childElementCount",
    ],
    bool: [],
    obj: ["classList", "part", "attributes", "children"],
    nul: [
      "prefix",
      "shadowRoot",
      "role",
      "ariaAtomic",
      "ariaAutoComplete",
      "ariaBrailleLabel",
      "ariaBrailleRoleDescription",
      "ariaBusy",
      "ariaChecked",
      "ariaColCount",
      "ariaColIndex",
      "ariaColIndexText",
      "ariaColSpan",
      "ariaCurrent",
      "ariaDescription",
      "ariaDisabled",
      "ariaExpanded",
      "ariaHasPopup",
      "ariaHidden",
      "ariaInvalid",
      "ariaKeyShortcuts",
      "ariaLabel",
      "ariaLevel",
      "ariaLive",
      "ariaModal",
      "ariaMultiLine",
      "ariaMultiSelectable",
      "ariaOrientation",
      "ariaPlaceholder",
      "ariaPosInSet",
      "ariaPressed",
      "ariaReadOnly",
      "ariaRequired",
      "ariaRoleDescription",
      "ariaRowCount",
      "ariaRowIndex",
      "ariaRowIndexText",
      "ariaRowSpan",
      "ariaSelected",
      "ariaSetSize",
      "ariaSort",
      "ariaValueMax",
      "ariaValueMin",
      "ariaValueNow",
      "ariaValueText",
      "ariaRelevant",
      "previousElementSibling",
      "nextElementSibling",
      "firstElementChild",
      "lastElementChild",
      "assignedSlot",
    ],
    consts: {},
  },
  Node: {
    fn: [
      "getRootNode",
      "hasChildNodes",
      "normalize",
      "cloneNode",
      "isEqualNode",
      "isSameNode",
      "compareDocumentPosition",
      "contains",
      "lookupPrefix",
      "lookupNamespaceURI",
      "isDefaultNamespace",
      "insertBefore",
      "appendChild",
      "replaceChild",
      "removeChild",
    ],
    str: ["nodeName", "baseURI", "textContent"],
    num: [],
    bool: ["isConnected"],
    obj: ["ownerDocument", "childNodes"],
    nul: [
      "parentNode",
      "parentElement",
      "firstChild",
      "lastChild",
      "previousSibling",
      "nextSibling",
      "nodeValue",
    ],
    consts: {
      ELEMENT_NODE: 1,
      ATTRIBUTE_NODE: 2,
      TEXT_NODE: 3,
      CDATA_SECTION_NODE: 4,
      ENTITY_REFERENCE_NODE: 5,
      ENTITY_NODE: 6,
      PROCESSING_INSTRUCTION_NODE: 7,
      COMMENT_NODE: 8,
      DOCUMENT_NODE: 9,
      DOCUMENT_TYPE_NODE: 10,
      DOCUMENT_FRAGMENT_NODE: 11,
      NOTATION_NODE: 12,
      DOCUMENT_POSITION_DISCONNECTED: 1,
      DOCUMENT_POSITION_PRECEDING: 2,
      DOCUMENT_POSITION_FOLLOWING: 4,
      DOCUMENT_POSITION_CONTAINS: 8,
      DOCUMENT_POSITION_CONTAINED_BY: 16,
      DOCUMENT_POSITION_IMPLEMENTATION_SPECIFIC: 32,
    },
  },
  EventTarget: {
    fn: ["addEventListener", "removeEventListener", "dispatchEvent"],
    str: [],
    num: [],
    bool: [],
    obj: [],
    nul: [],
    consts: {},
  },
  HTMLIFrameElement: {
    fn: ["getSVGDocument"],
    str: [
      "src",
      "srcdoc",
      "name",
      "width",
      "height",
      "align",
      "scrolling",
      "frameBorder",
      "longDesc",
      "marginHeight",
      "marginWidth",
    ],
    num: [],
    bool: ["allowFullscreen"],
    obj: [],
    nul: ["contentDocument", "contentWindow"],
    consts: {},
  },
  Document: {
    fn: [
      "getElementsByTagName",
      "getElementsByTagNameNS",
      "getElementsByClassName",
      "createElement",
      "createElementNS",
      "createDocumentFragment",
      "createTextNode",
      "createCDATASection",
      "createComment",
      "createProcessingInstruction",
      "importNode",
      "adoptNode",
      "createAttribute",
      "createAttributeNS",
      "createEvent",
      "createRange",
      "createNodeIterator",
      "createTreeWalker",
      "getElementsByName",
      "open",
      "close",
      "write",
      "writeln",
      "hasFocus",
      "clear",
      "captureEvents",
      "releaseEvents",
      "getSelection",
      "createExpression",
      "createNSResolver",
      "evaluate",
      "getElementById",
      "prepend",
      "append",
      "replaceChildren",
      "querySelector",
      "querySelectorAll",
    ],
    str: [
      "URL",
      "documentURI",
      "compatMode",
      "characterSet",
      "charset",
      "inputEncoding",
      "contentType",
      "referrer",
      "cookie",
      "lastModified",
      "readyState",
      "title",
      "dir",
      "visibilityState",
    ],
    num: [],
    bool: ["hidden"],
    obj: [
      "implementation",
      "doctype",
      "documentElement",
      "body",
      "head",
      "images",
      "embeds",
      "plugins",
      "links",
      "forms",
      "scripts",
      "defaultView",
      "anchors",
      "applets",
      "activeElement",
      "styleSheets",
      "adoptedStyleSheets",
      "children",
      "firstElementChild",
      "lastElementChild",
    ],
    nul: [
      "currentScript",
      "onreadystatechange",
      "onabort",
      "onauxclick",
      "onbeforeinput",
      "onbeforematch",
      "onbeforetoggle",
      "onblur",
      "oncancel",
      "oncanplay",
      "oncanplaythrough",
      "onchange",
      "onclick",
      "onclose",
      "oncontextlost",
      "oncontextmenu",
      "oncontextrestored",
      "oncopy",
      "oncuechange",
      "oncut",
      "ondblclick",
      "ondrag",
      "ondragend",
      "ondragenter",
      "ondragleave",
      "ondragover",
      "ondragstart",
      "ondrop",
      "ondurationchange",
      "onemptied",
      "onended",
      "onerror",
      "onfocus",
      "onformdata",
      "oninput",
      "oninvalid",
      "onkeydown",
      "onkeypress",
      "onkeyup",
      "onload",
      "onloadeddata",
      "onloadedmetadata",
      "onloadstart",
      "onmousedown",
      "onmouseenter",
      "onmouseleave",
      "onmousemove",
      "onmouseout",
      "onmouseover",
      "onmouseup",
      "onpaste",
      "onpause",
      "onplay",
      "onplaying",
      "onprogress",
      "onratechange",
      "onreset",
      "onresize",
      "onscroll",
      "onscrollend",
      "onsecuritypolicyviolation",
      "onseeked",
      "onseeking",
      "onselect",
      "onslotchange",
      "onstalled",
      "onsubmit",
      "onsuspend",
      "ontimeupdate",
      "ontoggle",
      "onvolumechange",
      "onwaiting",
      "onwebkitanimationend",
      "onwebkitanimationiteration",
      "onwebkitanimationstart",
      "onwebkittransitionend",
      "onwheel",
      "ontouchstart",
      "ontouchend",
      "ontouchmove",
      "ontouchcancel",
      "onpointerover",
      "onpointerenter",
      "onpointerdown",
      "onpointermove",
      "onpointerrawupdate",
      "onpointerup",
      "onpointercancel",
      "onpointerout",
      "onpointerleave",
      "ongotpointercapture",
      "onlostpointercapture",
    ],
    consts: { childElementCount: 1 },
  },
  MouseEvent: {
    fn: ["getModifierState", "initMouseEvent"],
    str: [],
    num: [
      "screenX",
      "screenY",
      "clientX",
      "clientY",
      "button",
      "buttons",
      "pageX",
      "pageY",
      "x",
      "y",
      "offsetX",
      "offsetY",
      "movementX",
      "movementY",
    ],
    bool: ["ctrlKey", "shiftKey", "altKey", "metaKey"],
    obj: [],
    nul: ["relatedTarget"],
    consts: {},
  },
  UIEvent: {
    fn: ["initUIEvent"],
    str: [],
    num: ["detail", "which"],
    bool: [],
    obj: [],
    nul: ["view"],
    consts: {},
  },
  Event: {
    fn: [
      "composedPath",
      "stopPropagation",
      "stopImmediatePropagation",
      "preventDefault",
      "initEvent",
    ],
    str: ["type"],
    num: ["eventPhase", "NONE"],
    bool: [
      "cancelBubble",
      "bubbles",
      "cancelable",
      "returnValue",
      "defaultPrevented",
      "composed",
    ],
    obj: [],
    nul: ["target", "srcElement", "currentTarget"],
    consts: {
      CAPTURING_PHASE: 1,
      AT_TARGET: 2,
      BUBBLING_PHASE: 3,
    },
  },
};

function applyProto(ctor: { prototype: object }, spec: ProtoSchema): void {
  const proto = ctor.prototype;
  for (const key of spec.fn) {
    if (!(key in proto)) {
      Object.defineProperty(proto, key, {
        configurable: true,
        writable: true,
        value: function noop(): undefined {
          return undefined;
        },
      });
    }
  }
  for (const key of spec.str) {
    if (!(key in proto)) {
      const slot = `__${key}`;
      Object.defineProperty(proto, key, {
        configurable: true,
        enumerable: true,
        get(this: object): string {
          const val = Reflect.get(this, slot);
          return typeof val === "string" ? val : "";
        },
        set(this: object, value: unknown): void {
          Reflect.set(this, slot, String(value));
        },
      });
    }
  }
  for (const key of spec.num) {
    if (!(key in proto)) {
      const slot = `__${key}`;
      Object.defineProperty(proto, key, {
        configurable: true,
        enumerable: true,
        get(this: object): number {
          const val = Reflect.get(this, slot);
          return typeof val === "number" ? val : 0;
        },
        set(this: object, value: unknown): void {
          Reflect.set(this, slot, Number(value));
        },
      });
    }
  }
  for (const key of spec.bool) {
    if (!(key in proto)) {
      const slot = `__${key}`;
      Object.defineProperty(proto, key, {
        configurable: true,
        enumerable: true,
        get(this: object): boolean {
          const val = Reflect.get(this, slot);
          return typeof val === "boolean" ? val : false;
        },
        set(this: object, value: unknown): void {
          Reflect.set(this, slot, Boolean(value));
        },
      });
    }
  }
  for (const key of spec.nul) {
    if (!(key in proto)) {
      const slot = `__${key}`;
      Object.defineProperty(proto, key, {
        configurable: true,
        enumerable: true,
        get(this: object): unknown {
          const val = Reflect.get(this, slot);
          return val === undefined ? null : val;
        },
        set(this: object, value: unknown): void {
          Reflect.set(this, slot, value);
        },
      });
    }
  }
  for (const key of spec.obj) {
    if (!(key in proto)) {
      const slot = `__${key}`;
      Object.defineProperty(proto, key, {
        configurable: true,
        enumerable: true,
        get(this: object): object {
          const existing = Reflect.get(this, slot);
          if (typeof existing === "object" && existing !== null) {
            return existing;
          }
          const created: Record<string, unknown> = {};
          Reflect.set(this, slot, created);
          return created;
        },
      });
    }
  }
  for (const [key, value] of Object.entries(spec.consts)) {
    Object.defineProperty(ctor, key, { value, enumerable: true });
    Object.defineProperty(proto, key, { value, enumerable: true });
  }
}

interface EventInitOptions {
  bubbles?: boolean;
  cancelable?: boolean;
  composed?: boolean;
}

class BgEvent {
  private _type: string;
  private _bubbles: boolean;
  private _cancelable: boolean;
  private _composed: boolean;
  private _timeStamp: number;

  constructor(type = "", init: EventInitOptions = {}) {
    this._type = String(type);
    this._bubbles = Boolean(init.bubbles);
    this._cancelable = Boolean(init.cancelable);
    this._composed = Boolean(init.composed);
    this._timeStamp = Date.now();
  }

  get type(): string {
    return this._type;
  }
  get bubbles(): boolean {
    return this._bubbles;
  }
  get cancelable(): boolean {
    return this._cancelable;
  }
  get composed(): boolean {
    return this._composed;
  }
  get timeStamp(): number {
    return this._timeStamp;
  }
  get isTrusted(): boolean {
    return false;
  }

  initEvent(type: string, bubbles = false, cancelable = false): void {
    this._type = String(type);
    this._bubbles = Boolean(bubbles);
    this._cancelable = Boolean(cancelable);
  }
}
applyProto(BgEvent, DOM_SCHEMA.Event);

class BgUIEvent extends BgEvent {
  private _view: unknown = null;
  private _detail = 0;

  get view(): unknown {
    return this._view;
  }
  get detail(): number {
    return this._detail;
  }

  initUIEvent(
    type: string,
    bubbles = false,
    cancelable = false,
    view: unknown = null,
    detail = 0,
  ): void {
    this.initEvent(type, bubbles, cancelable);
    this._view = view;
    this._detail = detail;
  }
}
applyProto(BgUIEvent, DOM_SCHEMA.UIEvent);

class BgMouseEvent extends BgUIEvent {
  private _screenX = 0;
  private _screenY = 0;
  private _clientX = 0;
  private _clientY = 0;
  private _ctrlKey = false;
  private _altKey = false;
  private _shiftKey = false;
  private _metaKey = false;
  private _button = 0;
  private _relatedTarget: unknown = null;

  get screenX(): number {
    return this._screenX;
  }
  get screenY(): number {
    return this._screenY;
  }
  get clientX(): number {
    return this._clientX;
  }
  get clientY(): number {
    return this._clientY;
  }
  get ctrlKey(): boolean {
    return this._ctrlKey;
  }
  get altKey(): boolean {
    return this._altKey;
  }
  get shiftKey(): boolean {
    return this._shiftKey;
  }
  get metaKey(): boolean {
    return this._metaKey;
  }
  get button(): number {
    return this._button;
  }
  get relatedTarget(): unknown {
    return this._relatedTarget;
  }

  initMouseEvent(
    type: string,
    bubbles = false,
    cancelable = false,
    view: unknown = null,
    detail = 0,
    screenX = 0,
    screenY = 0,
    clientX = 0,
    clientY = 0,
    ctrlKey = false,
    altKey = false,
    shiftKey = false,
    metaKey = false,
    button = 0,
    relatedTarget: unknown = null,
  ): void {
    this.initUIEvent(type, bubbles, cancelable, view, detail);
    this._screenX = screenX;
    this._screenY = screenY;
    this._clientX = clientX;
    this._clientY = clientY;
    this._ctrlKey = Boolean(ctrlKey);
    this._altKey = Boolean(altKey);
    this._shiftKey = Boolean(shiftKey);
    this._metaKey = Boolean(metaKey);
    this._button = button;
    this._relatedTarget = relatedTarget;
  }
}
applyProto(BgMouseEvent, DOM_SCHEMA.MouseEvent);

class BgEventTarget {
  addEventListener(): void {}
  removeEventListener(): void {}
  dispatchEvent(): boolean {
    return true;
  }
}
applyProto(BgEventTarget, DOM_SCHEMA.EventTarget);

class BgNode extends BgEventTarget {
  private readonly _nodeType: number;
  protected readonly _childNodes: BgNode[] = [];
  protected _parentNode: BgNode | null = null;

  constructor(nodeType = 1) {
    super();
    this._nodeType = nodeType;
  }

  get nodeType(): number {
    return this._nodeType;
  }
  get childNodes(): BgNode[] {
    return this._childNodes;
  }
  get parentNode(): BgNode | null {
    return this._parentNode;
  }

  appendChild(child: BgNode): BgNode {
    child._parentNode = this;
    this._childNodes.push(child);
    return child;
  }

  removeChild(child: BgNode): BgNode {
    const idx = this._childNodes.indexOf(child);
    if (idx !== -1) {
      this._childNodes.splice(idx, 1);
    }
    child._parentNode = null;
    return child;
  }
}
applyProto(BgNode, DOM_SCHEMA.Node);

class BgElement extends BgNode {
  private readonly _tagName: string;
  private readonly _attrs = new Map<string, string>();
  private readonly _style: Record<string, string> = {};

  constructor(tagName = "DIV") {
    super(1);
    this._tagName = String(tagName).toUpperCase();
  }

  get tagName(): string {
    return this._tagName;
  }
  get nodeName(): string {
    return this._tagName;
  }
  get localName(): string {
    return this._tagName.toLowerCase();
  }
  get style(): Record<string, string> {
    return this._style;
  }
  get children(): BgNode[] {
    return this._childNodes;
  }

  setAttribute(name: string, value: string): void {
    this._attrs.set(String(name), String(value));
  }
  getAttribute(name: string): string | null {
    return this._attrs.get(String(name)) ?? null;
  }
  hasAttribute(name: string): boolean {
    return this._attrs.has(String(name));
  }
  removeAttribute(name: string): void {
    this._attrs.delete(String(name));
  }
  getBoundingClientRect(): {
    top: number;
    left: number;
    bottom: number;
    right: number;
    width: number;
    height: number;
    x: number;
    y: number;
  } {
    return {
      top: 0,
      left: 0,
      bottom: 0,
      right: 0,
      width: 0,
      height: 0,
      x: 0,
      y: 0,
    };
  }
}
applyProto(BgElement, DOM_SCHEMA.Element);

class BgHTMLElement extends BgElement {}
applyProto(BgHTMLElement, DOM_SCHEMA.HTMLElement);

class BgHTMLImageElement extends BgHTMLElement {
  constructor() {
    super("IMG");
  }
}
applyProto(BgHTMLImageElement, DOM_SCHEMA.HTMLImageElement);

class BgHTMLIFrameElement extends BgHTMLElement {
  constructor() {
    super("IFRAME");
  }

  // BotGuard inspects contentWindow while the iframe is attached to document.body.
  get contentWindow(): typeof globalThis | null {
    return this._parentNode !== null ? globalThis : null;
  }
  get contentDocument(): unknown {
    return this._parentNode !== null ? Reflect.get(globalThis, "document") : null;
  }
}
applyProto(BgHTMLIFrameElement, DOM_SCHEMA.HTMLIFrameElement);

class BgDocument extends BgNode {
  private _cookie = "";
  private readonly _documentElement: BgHTMLElement;
  private readonly _head: BgHTMLElement;
  private readonly _body: BgHTMLElement;

  constructor() {
    super(9);
    this._documentElement = new BgHTMLElement("HTML");
    this._head = new BgHTMLElement("HEAD");
    this._body = new BgHTMLElement("BODY");
    this._documentElement.appendChild(this._head);
    this._documentElement.appendChild(this._body);
  }

  get nodeName(): string {
    return "#document";
  }
  get readyState(): string {
    return "complete";
  }
  get hidden(): boolean {
    return false;
  }
  get visibilityState(): string {
    return "visible";
  }
  get cookie(): string {
    return this._cookie;
  }
  set cookie(value: string) {
    this._cookie = String(value);
  }
  get referrer(): string {
    return YOUTUBE_URL;
  }
  get domain(): string {
    return YOUTUBE_DOMAIN;
  }
  get URL(): string {
    return YOUTUBE_URL;
  }
  get defaultView(): typeof globalThis {
    return globalThis;
  }
  get documentElement(): BgHTMLElement {
    return this._documentElement;
  }
  get head(): BgHTMLElement {
    return this._head;
  }
  get body(): BgHTMLElement {
    return this._body;
  }

  createElement(tag: string): BgHTMLElement {
    const normalized = String(tag).toLowerCase();
    if (normalized === "iframe") {
      return new BgHTMLIFrameElement();
    }
    if (normalized === "img") {
      return new BgHTMLImageElement();
    }
    return new BgHTMLElement(tag);
  }

  createElementNS(_ns: string, tag: string): BgHTMLElement {
    return this.createElement(tag);
  }

  createTextNode(text: string): BgNode {
    const node = new BgNode(3);
    Reflect.set(node, "textContent", String(text));
    return node;
  }

  createEvent(type: string): BgEvent {
    const normalized = String(type || "").toLowerCase();
    if (normalized === "mouseevent" || normalized === "mouseevents") {
      return new BgMouseEvent();
    }
    if (normalized === "uievent" || normalized === "uievents") {
      return new BgUIEvent();
    }
    if (
      normalized === "event" ||
      normalized === "events" ||
      normalized === "htmlevents" ||
      normalized === "customevent"
    ) {
      return new BgEvent();
    }
    throw new Error(`NotSupportedError: ${type}`);
  }

  getElementById(): null {
    return null;
  }
  getElementsByTagName(): BgElement[] {
    return [];
  }
  querySelector(): null {
    return null;
  }
  querySelectorAll(): BgElement[] {
    return [];
  }
}
applyProto(BgDocument, DOM_SCHEMA.Document);

function defineGlobalIfMissing(key: string, value: unknown): void {
  if (typeof Reflect.get(globalThis, key) === "undefined") {
    Object.defineProperty(globalThis, key, {
      value,
      configurable: true,
      writable: true,
    });
  }
}

function installBase64Polyfills(): void {
  defineGlobalIfMissing("btoa", (input: string): string => {
    const str = String(input);
    let out = "";
    for (let i = 0; i < str.length; i += 3) {
      const a = str.charCodeAt(i);
      const b = i + 1 < str.length ? str.charCodeAt(i + 1) : 0;
      const c = i + 2 < str.length ? str.charCodeAt(i + 2) : 0;
      const triplet = (a << 16) | (b << 8) | c;
      out += BASE64_CHARS[(triplet >> 18) & 63];
      out += BASE64_CHARS[(triplet >> 12) & 63];
      out += i + 1 < str.length ? BASE64_CHARS[(triplet >> 6) & 63] : "=";
      out += i + 2 < str.length ? BASE64_CHARS[triplet & 63] : "=";
    }
    return out;
  });

  const rev = new Int16Array(128).fill(-1);
  for (let i = 0; i < BASE64_CHARS.length; i++) {
    rev[BASE64_CHARS.charCodeAt(i)] = i;
  }
  defineGlobalIfMissing("atob", (input: string): string => {
    const str = String(input).replace(/[\t\n\f\r =]/g, "");
    let out = "";
    for (let i = 0; i < str.length; i += 4) {
      const a = rev[str.charCodeAt(i)];
      const b = rev[str.charCodeAt(i + 1)];
      const c = i + 2 < str.length ? rev[str.charCodeAt(i + 2)] : -1;
      const d = i + 3 < str.length ? rev[str.charCodeAt(i + 3)] : -1;
      out += String.fromCharCode((a << 2) | (b >> 4));
      if (c !== -1) {
        out += String.fromCharCode(((b & 15) << 4) | (c >> 2));
      }
      if (d !== -1) {
        out += String.fromCharCode(((c & 3) << 6) | d);
      }
    }
    return out;
  });
}

function installTimerPolyfills(): void {
  if (typeof Reflect.get(globalThis, "setTimeout") !== "undefined") {
    return;
  }
  // QuickJS WASM has no OS timer thread. Short timers (<= 250ms, used by
  // BotGuard's VM yielding) run on the microtask queue, while long watchdog
  // timers (such as BotGuardClient's 3000ms timeout) are tracked without
  // firing prematurely.
  let nextTimerId = 1;
  const activeTimers = new Set<number>();
  defineGlobalIfMissing(
    "setTimeout",
    (callback: (...args: unknown[]) => void, delay = 0, ...args: unknown[]): number => {
      const id = nextTimerId++;
      activeTimers.add(id);
      if (delay <= SHORT_TIMER_THRESHOLD_MS) {
        Promise.resolve().then(() => {
          if (activeTimers.delete(id) && typeof callback === "function") {
            callback(...args);
          }
        });
      }
      return id;
    },
  );
  defineGlobalIfMissing("clearTimeout", (id: number): void => {
    activeTimers.delete(id);
  });
}

let polyfillsInstalled = false;

export function installBotGuardPolyfills(): void {
  if (polyfillsInstalled) {
    return;
  }
  polyfillsInstalled = true;

  installBase64Polyfills();
  installTimerPolyfills();

  defineGlobalIfMissing("window", globalThis);
  defineGlobalIfMissing("self", globalThis);
  defineGlobalIfMissing("document", new BgDocument());
  defineGlobalIfMissing("addEventListener", () => {});
  defineGlobalIfMissing("removeEventListener", () => {});

  const perfStart = Date.now();
  defineGlobalIfMissing("performance", {
    now: () => Date.now() - perfStart,
    timeOrigin: perfStart,
  });

  defineGlobalIfMissing("crypto", {
    getRandomValues<T extends ArrayBufferView>(arr: T): T {
      const bytes = new Uint8Array(arr.buffer, arr.byteOffset, arr.byteLength);
      for (let i = 0; i < bytes.length; i++) {
        bytes[i] = Math.floor(Math.random() * 256);
      }
      return arr;
    },
  });

  defineGlobalIfMissing("navigator", {
    userAgent: BROWSER_USER_AGENT,
    platform: "MacIntel",
    language: "en-US",
    languages: ["en-US", "en"],
    vendor: "Google Inc.",
    hardwareConcurrency: 8,
    deviceMemory: 8,
    maxTouchPoints: 0,
    webdriver: false,
    cookieEnabled: true,
    onLine: true,
    plugins: [],
    mimeTypes: [],
  });

  defineGlobalIfMissing("location", {
    href: YOUTUBE_URL,
    origin: YOUTUBE_ORIGIN,
    protocol: "https:",
    host: YOUTUBE_DOMAIN,
    hostname: YOUTUBE_DOMAIN,
    port: "",
    pathname: "/",
    search: "",
    hash: "",
    toString(): string {
      return YOUTUBE_URL;
    },
  });

  defineGlobalIfMissing("screen", {
    width: 1920,
    height: 1080,
    availWidth: 1920,
    availHeight: 1040,
    colorDepth: 24,
    pixelDepth: 24,
  });

  defineGlobalIfMissing(
    "DOMException",
    class BgDOMException extends Error {
      constructor(message = "", name = "Error") {
        super(message);
        this.name = name;
      }
    },
  );

  defineGlobalIfMissing("innerWidth", 1920);
  defineGlobalIfMissing("innerHeight", 1080);
  defineGlobalIfMissing("outerWidth", 1920);
  defineGlobalIfMissing("outerHeight", 1080);
  defineGlobalIfMissing("devicePixelRatio", 1);

  defineGlobalIfMissing("Event", BgEvent);
  defineGlobalIfMissing("UIEvent", BgUIEvent);
  defineGlobalIfMissing("MouseEvent", BgMouseEvent);
  defineGlobalIfMissing("EventTarget", BgEventTarget);
  defineGlobalIfMissing("Node", BgNode);
  defineGlobalIfMissing("Element", BgElement);
  defineGlobalIfMissing("HTMLElement", BgHTMLElement);
  defineGlobalIfMissing("HTMLImageElement", BgHTMLImageElement);
  defineGlobalIfMissing("HTMLIFrameElement", BgHTMLIFrameElement);
  defineGlobalIfMissing("Document", BgDocument);
}
