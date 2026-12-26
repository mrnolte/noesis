// Tests of what is known not to work yet.

/** Passes while `body` fails as `says`: what the test asks for is right, the app does not do it yet. Fails once it
 *  works, so that the test takes over, and when it fails for another reason. */
export async function knownGap(says: string | RegExp, body: () => void | Promise<void>): Promise<void> {
  let error: unknown;
  try {
    await body();
  } catch (thrown) {
    error = thrown;
  }
  if (error === undefined) throw new Error(`works now, ask for it without knownGap: ${says}`);
  const message = error instanceof Error ? error.message : String(error);
  if (typeof says === "string" ? !message.includes(says) : !says.test(message)) {
    throw new Error(`expected to fail with ${says}, but: ${message}`, { cause: error });
  }
}
