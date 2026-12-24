import { useIsPresent } from "motion/react";
import { useEffect, useRef } from "react";
import { useStore } from "./store";

/** Los diálogos abiertos, del primero al último. Solo el de encima atiende al teclado. */
const open: object[] = [];

/** ¿Hay algún diálogo abierto? */
export const modalOpen = () => open.length > 0;

const FOCUSABLE = "a[href], button, input, select, textarea, iframe, [tabindex]:not([tabindex='-1'])";

const focusable = (box: HTMLElement) =>
  [...box.querySelectorAll<HTMLElement>(FOCUSABLE)].filter((el) => !el.matches(":disabled") && el.getClientRects().length > 0);

/**
 * Lo que tiene que hacer cualquier diálogo: Esc cierra solo el de encima, el tabulador no se sale de él y, al
 * cerrarse, el foco vuelve a donde estaba. Devuelve la referencia que se le pone a la caja del diálogo.
 */
export function useModal(close: () => void) {
  const box = useRef<HTMLDivElement>(null);
  const onClose = useRef(close);
  onClose.current = close;
  // Mientras se va con su animación ya no cuenta.
  const present = useIsPresent();

  useEffect(() => {
    if (!present) return;
    const me = {};
    open.push(me);
    const el = box.current;
    const before = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    if (el && !el.contains(document.activeElement)) {
      el.tabIndex = -1;
      el.focus({ preventScroll: true });
    }
    const onKey = (e: KeyboardEvent) => {
      // El menú del botón derecho va por encima de los diálogos y tiene sus propias teclas.
      if (open[open.length - 1] !== me || useStore.getState().menu) return;
      if (e.key === "Escape") {
        e.stopImmediatePropagation();
        onClose.current();
      } else if (e.key === "Tab" && el) {
        const all = focusable(el);
        const at = all.indexOf(document.activeElement as HTMLElement);
        const leaving = at < 0 || at === (e.shiftKey ? 0 : all.length - 1);
        if (!leaving) return;
        e.preventDefault();
        (e.shiftKey ? all[all.length - 1] : all[0])?.focus();
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      open.splice(open.indexOf(me), 1);
      // Solo si nadie más lo ha cogido (otro diálogo que se ha abierto desde este).
      const active = document.activeElement;
      if (before?.isConnected && (!active || active === document.body || el?.contains(active))) before.focus({ preventScroll: true });
    };
  }, [present]);

  return box;
}
