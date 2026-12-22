/** Photo dates are the camera's wall-clock time labelled UTC. Always read them with the UTC getters: the
 *  local ones move evening shots to the next day, month or year. */
export function takenYear(taken_at: string): number {
  return new Date(taken_at).getUTCFullYear();
}

export function takenMonth(taken_at: string): number {
  return new Date(taken_at).getUTCMonth() + 1;
}

export function yearMonthKey(taken_at: string | null | undefined): string {
  if (!taken_at) return '__nodate__';
  return `${takenYear(taken_at)}-${String(takenMonth(taken_at)).padStart(2, '0')}`;
}

export function parseYearMonth(key: string): { year: number; month: number } | null {
  if (key === '__nodate__') return null;
  const [year, month] = key.split('-').map(Number);
  return { year, month };
}
