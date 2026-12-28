// The part of a conversation that scrolls, between what is above it and the field for the next question. Every
// conversation with the AI works the same way (DESIGN.md, "One chat style"): it grows with its answers and pushes the
// field down until the bottom of the window; from then on the field stays there and what was said scrolls.

import { useLayoutEffect, useRef, type ReactNode, type RefObject } from "react";

/** This near the end counts as at the end. */
const NEAR = 24;

export function ChatScroll({
  children,
  className = "",
  asked,
  fromEnd = false,
  live = false,
  place,
}: {
  children: ReactNode;
  className?: string;
  /** Changes with each question the learner sends: the end is shown then, and followed as the answer is written. */
  asked: number;
  /** Opens at the end (a conversation from before) rather than the top (a meaning to read). */
  fromEnd?: boolean;
  /** Screen readers say what is added. */
  live?: boolean;
  /** Remembers how far it was scrolled while something else takes this one's place. */
  place?: RefObject<number>;
}) {
  const view = useRef<HTMLDivElement>(null);
  const content = useRef<HTMLDivElement>(null);
  /** The end is kept in view, until the learner scrolls up to read. */
  const follow = useRef(fromEnd);
  const toEnd = () => {
    const v = view.current;
    if (v && follow.current) v.scrollTop = v.scrollHeight;
  };

  const last = useRef(asked);
  useLayoutEffect(() => {
    if (last.current === asked) return;
    last.current = asked;
    follow.current = true;
    toEnd();
  }, [asked]);
  useLayoutEffect(() => {
    if (place?.current && view.current) view.current.scrollTop = place.current;
    // The answer grew, or the window changed.
    const sizes = new ResizeObserver(toEnd);
    sizes.observe(view.current!);
    sizes.observe(content.current!);
    return () => sizes.disconnect();
  }, [place]);

  return (
    <div
      ref={view}
      className="chat-scroll"
      // Once clicked, the arrow keys scroll it, rather than going to another sentence of the page.
      tabIndex={0}
      onKeyDown={(e) => {
        const v = e.currentTarget;
        if (/^(Arrow(Up|Down)|Page(Up|Down))$/.test(e.key) && v.scrollHeight > v.clientHeight) e.stopPropagation();
      }}
      onScroll={(e) => {
        const v = e.currentTarget;
        follow.current = v.scrollHeight - v.scrollTop - v.clientHeight < NEAR;
        if (place) place.current = v.scrollTop;
      }}
    >
      <div ref={content} className={className} aria-live={live ? "polite" : undefined}>
        {children}
      </div>
    </div>
  );
}
