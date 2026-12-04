/**
 * A trip's offline files in memory, shaped as the server writes them
 * (`trip_exports.rs`): the placed stops as GPX waypoints or GeoJSON points, and
 * every timed stop and booking as a floating-time calendar event.
 */
import type { TripExportFormat, TripSnapshot } from '../trip-types.ts';

const xml = (text: string): string =>
  text.replace(/[<>&"']/g, (c) => `&#${String(c.codePointAt(0))};`);
const ics = (text: string): string =>
  text
    .replace(/[\\;,]/g, (c) => `\\${c}`)
    .replace(/\r\n?|\n/g, '\\n')
    // eslint-disable-next-line no-control-regex -- control characters are what is dropped
    .replace(/[\u0000-\u001f\u007f]/g, '');
const stamp = (date: string, clock?: string | null): string =>
  `${date.replaceAll('-', '')}T${(clock ?? '00:00').replace(':', '')}00`;

export function exportText(trip: TripSnapshot, format: TripExportFormat): string {
  const placed = trip.stops.filter(
    (stop) => typeof stop.lat === 'number' && typeof stop.lng === 'number',
  );
  if (format === 'geojson') {
    return JSON.stringify({
      type: 'FeatureCollection',
      features: placed.map((stop) => ({
        type: 'Feature',
        geometry: { type: 'Point', coordinates: [stop.lng, stop.lat] },
        properties: {
          title: stop.title,
          dayDate: stop.dayDate,
          arriveTime: stop.arriveTime ?? null,
        },
      })),
    });
  }
  if (format === 'gpx') {
    const points = placed
      .map(
        (s) =>
          `<wpt lat="${String(s.lat)}" lon="${String(s.lng)}"><name>${xml(s.title)}</name></wpt>`,
      )
      .join('');
    return `<?xml version="1.0" encoding="UTF-8"?><gpx version="1.1" creator="fvoci" xmlns="http://www.topografix.com/GPX/1/1">${points}</gpx>`;
  }
  const events = [
    ...trip.stops
      .filter((stop) => stop.arriveTime)
      .map((s) => [
        s.id,
        stamp(s.dayDate, s.arriveTime),
        stamp(s.dayDate, s.departTime ?? s.arriveTime),
        s.title,
      ]),
    ...trip.bookings
      .filter((b) => /^\d{4}-\d\d-\d\d/.test(b.startAt))
      .map((b) => [
        b.id,
        stamp(b.startAt.slice(0, 10), b.startAt.slice(11, 16) || null),
        stamp((b.endAt || b.startAt).slice(0, 10), (b.endAt || b.startAt).slice(11, 16) || null),
        b.provider,
      ]),
  ];
  // RFC 5545: every event has its stamp (UTC), and an end only after its start.
  const now = `${new Date().toISOString().replace(/[-:]/g, '').slice(0, 15)}Z`;
  const body = events
    .map(([id = '', start = '', end = '', title = '']) =>
      [
        'BEGIN:VEVENT',
        `UID:${id}@fvoci`,
        `DTSTAMP:${now}`,
        `DTSTART:${start}`,
        ...(end > start ? [`DTEND:${end}`] : []),
        `SUMMARY:${ics(title)}`,
        'END:VEVENT',
      ].join('\r\n'),
    )
    .join('\r\n');
  return ['BEGIN:VCALENDAR', 'VERSION:2.0', 'PRODID:-//fvoci//trip//EN', body, 'END:VCALENDAR']
    .filter(Boolean)
    .join('\r\n');
}
