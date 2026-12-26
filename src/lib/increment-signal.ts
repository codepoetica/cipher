/** Consume only increases that occur after the mount-time baseline. */
export function createIncrementSignalGate(initial: number): (current: number) => boolean {
  let handled = initial;
  return (current: number) => {
    if (current <= handled) return false;
    handled = current;
    return true;
  };
}
