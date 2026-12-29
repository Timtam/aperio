/** One frame of the browser, or a tick where there is none. */
function frame(): Promise<void> {
  return new Promise((resolve) => {
    if (typeof requestAnimationFrame === 'function') requestAnimationFrame(() => resolve());
    else setTimeout(resolve, 0);
  });
}

/**
 * Settles once a dialog that closes has given the focus back: the close commits, then the
 * Modal does that in a microtask. What is opened or announced in the same commit would lose
 * the focus to the page, or the sentence to the focus moving back.
 */
export async function focusReturned(): Promise<void> {
  await frame();
  await frame();
}
