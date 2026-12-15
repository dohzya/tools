/**
 * Offset of the host time zone at `date`, in minutes east of UTC. It stays in
 * JS: the core has no clock nor time zone database.
 */
export function getLocalOffsetMinutes(date: Date = new Date()): number {
  return -date.getTimezoneOffset();
}
