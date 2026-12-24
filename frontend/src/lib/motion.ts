// The motions of the element catalog. With reduced motion only the result shows.
import type { Action } from 'svelte/action';

export const still = () => window.matchMedia('(prefers-reduced-motion: reduce)').matches;

const SOFT = 'cubic-bezier(0.2, 0.85, 0.25, 1)';

function move(e: Element, frames: Keyframe[], duration: number, easing = SOFT, options: KeyframeAnimationOptions = {}) {
  if (!still()) e.animate(frames, { duration, easing, fill: 'backwards', ...options });
}

/** The chosen mark of a menu travels from the old entry to the new one; the page below rises. */
export const travelMark: Action<HTMLElement, { rise?: string } | undefined> = (list, options) => {
  const observer = new MutationObserver((changes) => {
    let from: Element | undefined;
    let to: Element | undefined;
    for (const { target, attributeName, oldValue } of changes) {
      const now = (target as Element).hasAttribute(attributeName!);
      if (now === (oldValue !== null)) continue;
      if (now) to = target as Element;
      else from = target as Element;
    }
    if (!from || !to) return;
    const a = from.getBoundingClientRect();
    const b = to.getBoundingClientRect();
    if (!a.width || !b.width) return;
    move(
      to,
      [
        { transform: `translate(${a.left - b.left}px, ${a.top - b.top}px) scaleX(${a.width / b.width})`, transformOrigin: '0 0' },
        { transform: 'none', transformOrigin: '0 0' },
      ],
      240,
      'cubic-bezier(0.3, 1.25, 0.4, 1)',
      { pseudoElement: '::before' },
    );
    const page = options?.rise && document.querySelector(options.rise);
    if (page) move(page, [{ transform: 'translateY(9px)', opacity: 0.45 }, { transform: 'none', opacity: 1 }], 200);
  });
  observer.observe(list, { subtree: true, attributeFilter: ['aria-current'], attributeOldValue: true });
  return { destroy: () => observer.disconnect() };
};

/** A sign turns in. */
export const turnIn = (e: Element) => move(e, [{ transform: 'rotate(-70deg) scale(0.6)' }, { transform: 'none' }], 240, 'cubic-bezier(0.2, 1.5, 0.4, 1)');

/** An address that looks right draws a tick; one that is refused pushes its field back. */
export const fieldCheck: Action<HTMLElement> = (box) => {
  const input = box.querySelector('input')!;
  if (input.type !== 'email') return;
  const check = () => box.toggleAttribute('data-good', /^[^\s@]+@[^\s@.]+(\.[^\s@.]+)*\.[^\s@.]{2,}$/.test(input.value.trim()));
  // After the value is bound, so that a filled-in address is ticked as well.
  queueMicrotask(check);
  input.addEventListener('input', check);
  // On every check that refuses it, after the page has marked the field.
  const form = box.closest('form');
  const refused = () => requestAnimationFrame(() => box.classList.toggle('shove', input.getAttribute('aria-invalid') === 'true'));
  form?.addEventListener('submit', refused);
  const settle = () => box.classList.remove('shove');
  box.addEventListener('animationend', settle);
  return {
    destroy: () => {
      form?.removeEventListener('submit', refused);
      input.removeEventListener('input', check);
      box.removeEventListener('animationend', settle);
    },
  };
};

// The open list is part of the page: Escape closes the list and must not reach the window around it.
window.addEventListener(
  'keydown',
  (e) => {
    const list = e.key === 'Escape' && (e.target as Element).closest?.('select.pick-list');
    if (list && CSS.supports('selector(:open)') && list.matches(':open')) e.stopPropagation();
  },
  true,
);

// What was pressed last, so that a window can grow out of it.
let opener: DOMRect | null = null;
document.addEventListener(
  'click',
  (e) => {
    const pressed = (e.target as Element).closest('button, a');
    if (pressed && !pressed.closest('[role="dialog"], [role="alertdialog"]')) opener = pressed.getBoundingClientRect();
  },
  true,
);

/** Where a centred window starts from and returns to (see `window-open` in app.css). */
export function growFromOpener(node: HTMLElement) {
  const width = node.offsetWidth;
  const height = node.offsetHeight;
  if (!width || !height) return;
  const left = (window.innerWidth - width) / 2;
  const top = (window.innerHeight - height) / 2;
  const from = opener ?? new DOMRect(left, top + height / 2, width, 40);
  const scale = Math.min(1, Math.max(0.1, from.width / width));
  const set = (name: string, value: string) => node.style.setProperty(name, value);
  set('--from-x', `${from.left + from.width / 2 - left - (scale * width) / 2}px`);
  set('--from-y', `${from.top - top}px`);
  set('--from-scale', `${scale}`);
  set('--clip-x', `${Math.max(0, (width - from.width / scale) / 2)}px`);
  set('--clip-y', `${Math.max(0, height - from.height / scale)}px`);
}
