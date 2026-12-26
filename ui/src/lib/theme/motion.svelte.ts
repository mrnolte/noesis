// The one place that decides whether something moves: the system's wish for reduced motion always counts, and the
// user's setting can turn animations off besides. Styles follow the wish by its media query and the setting by
// `data-motion` on <html> (tokens.css).

let wanted = $state(true);

/** Lets this page move (`animations`), or not. */
export function applyMotion(animations: boolean) {
  wanted = animations;
  if (animations) delete document.documentElement.dataset.motion;
  else document.documentElement.dataset.motion = "off";
}

/** Whether nothing is to move: the system asks for reduced motion, or the user turned animations off. Components that
 *  ask follow the setting. */
export function motionReduced(): boolean {
  return !wanted || (typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches);
}
