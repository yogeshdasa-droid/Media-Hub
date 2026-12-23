import { ChevronLeft, ChevronRight } from "lucide-react";
import { Children, useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

/** Fila de tarjetas que se desplaza de lado, con flechas al pasar el ratón y con el teclado (← →). */
export function ScrollRow({ title, cardWidth, action, children }: { title: string; cardWidth: number; action?: ReactNode; children: ReactNode }) {
  const { t } = useTranslation();
  const rowRef = useRef<HTMLDivElement>(null);
  const [edges, setEdges] = useState({ left: false, right: false });
  const count = Children.count(children);

  const update = () => {
    const el = rowRef.current;
    if (!el) return;
    const left = el.scrollLeft > 4;
    const right = el.scrollLeft + el.clientWidth < el.scrollWidth - 4;
    // Mientras se desplaza no se repinta la fila: solo al llegar a un extremo o salir de él.
    setEdges((e) => (e.left === left && e.right === right ? e : { left, right }));
  };
  useEffect(() => {
    update();
    const el = rowRef.current;
    if (!el) return;
    const ro = new ResizeObserver(update);
    ro.observe(el);
    return () => ro.disconnect();
  }, [count, cardWidth]);

  const scroll = (dir: number) => {
    const el = rowRef.current;
    el?.scrollBy({ left: dir * el.clientWidth * 0.8, behavior: "smooth" });
  };

  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key !== "ArrowRight" && e.key !== "ArrowLeft") return;
    const cards = [...(rowRef.current?.children ?? [])];
    const at = cards.findIndex((c) => c.contains(document.activeElement));
    const next = cards[at + (e.key === "ArrowRight" ? 1 : -1)];
    if (at < 0 || !next) return;
    e.preventDefault();
    (next.matches("button") ? (next as HTMLElement) : next.querySelector<HTMLElement>("button"))?.focus();
  };

  return (
    <section className="continue" aria-label={title}>
      <div className="continue-head">
        <h2>{title}</h2>
        {action}
      </div>
      <div className="continue-wrap">
        <div ref={rowRef} className="continue-row" onScroll={update} onKeyDown={onKeyDown} style={{ ["--card-w" as string]: `${cardWidth}px` }}>
          {children}
        </div>
        {edges.left && (
          <button className="continue-arrow left" onClick={() => scroll(-1)} title={t("continue.previous")} tabIndex={-1}>
            <ChevronLeft size={22} />
          </button>
        )}
        {edges.right && (
          <button className="continue-arrow right" onClick={() => scroll(1)} title={t("continue.next")} tabIndex={-1}>
            <ChevronRight size={22} />
          </button>
        )}
      </div>
    </section>
  );
}
