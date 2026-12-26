/** Minimal jQuery-like wrapper around a host DOM element for `retrieveDisplayedMessage`. */

export interface JQueryLike<T extends Element> {
  readonly length: number;
  readonly jquery: string;
  [index: number]: T | undefined;
  get(): T[];
  get(index: number): T | undefined;
  text(): string;
  text(value: string): this;
  html(): string;
  html(value: string): this;
  attr(name: string): string | undefined;
  find(selector: string): JQueryLike<Element>;
  on(event: string, handler: EventListenerOrEventListenerObject): this;
}

class JQuerySelection<T extends Element> implements JQueryLike<T> {
  [index: number]: T | undefined;
  readonly jquery = '3.7.1-rusttavern';

  constructor(protected readonly elements: T[]) {
    elements.forEach((element, index) => {
      this[index] = element;
    });
  }

  get length(): number {
    return this.elements.length;
  }

  get(): T[];
  get(index: number): T | undefined;
  get(index?: number): T[] | T | undefined {
    if (index === undefined) return this.elements.slice();
    const normalized = index < 0 ? this.elements.length + index : index;
    return this.elements[normalized];
  }

  text(): string;
  text(value: string): this;
  text(value?: string): string | this {
    if (value === undefined) return this.elements.map((element) => element.textContent ?? '').join('');
    for (const element of this.elements) element.textContent = value;
    return this;
  }

  html(): string;
  html(value: string): this;
  html(value?: string): string | this {
    if (value === undefined) return this.elements.map((element) => element.innerHTML).join('');
    for (const element of this.elements) element.innerHTML = value;
    return this;
  }

  attr(name: string): string | undefined {
    return this.elements[0]?.getAttribute(name) ?? undefined;
  }

  find(selector: string): JQueryLike<Element> {
    const found: Element[] = [];
    for (const element of this.elements) found.push(...element.querySelectorAll(selector));
    return new JQuerySelection(found);
  }

  on(event: string, handler: EventListenerOrEventListenerObject): this {
    for (const element of this.elements) element.addEventListener(event, handler);
    return this;
  }
}

export function wrapSelection<T extends Element>(elements: T[]): JQueryLike<T> {
  return new JQuerySelection(elements);
}

/** Locate a rendered chat message element by its message id. */
export function findMessageElement(messageId: number): HTMLElement | null {
  const candidates = [
    `[data-message-id="${messageId}"]`,
    `[mesid="${messageId}"]`,
    `.mes[mesid="${messageId}"]`,
  ];
  for (const selector of candidates) {
    const element = document.querySelector(selector);
    if (element instanceof HTMLElement) return element;
  }
  return null;
}

export function retrieveDisplayedMessageElement(messageId: number): JQueryLike<HTMLElement> {
  const element = findMessageElement(messageId);
  if (!element) {
    throw new Error(`retrieveDisplayedMessage(${messageId}): 消息 ${messageId} 当前没有渲染在页面上`);
  }
  return new JQuerySelection([element]);
}
