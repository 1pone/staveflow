import type { ReactNode } from 'react'

// Line icons on a 24 × 24 grid, drawn for this app.
const shapes = {
  back: <path d="M15 4.5 7.5 12l7.5 7.5" strokeWidth="2.4" />,
  start: <><rect x="4.5" y="5" width="2.6" height="14" rx=".8" fill="currentColor" stroke="none" /><path d="M19.5 6v12l-10.5-6z" fill="currentColor" /></>,
  previous: <path d="M12 5.5 5.5 12l6.5 6.5M19 5.5 12.5 12l6.5 6.5" />,
  next: <path d="M12 5.5l6.5 6.5-6.5 6.5M5 5.5l6.5 6.5L5 18.5" />,
  play: <path d="M7.5 5v14l12-7z" fill="currentColor" />,
  pause: <><rect x="6.5" y="5" width="4" height="14" rx="1" fill="currentColor" stroke="none" /><rect x="13.5" y="5" width="4" height="14" rx="1" fill="currentColor" stroke="none" /></>,
  repeat: <path d="M3.5 11V9.5a3 3 0 0 1 3-3H20M17 3.5l3 3-3 3M20.5 13v1.5a3 3 0 0 1-3 3H4M7 20.5l-3-3 3-3" />,
  metronome: <path d="M8.5 4h4M8.5 4 4 19.5h16l-3-10.5M12.5 4l1 3.5M5.5 15h13M12 15l8-10.5" />,
  sliders: <><path d="M3.5 6.5h4M12.5 6.5h8M3.5 12h9M17.5 12h3M3.5 17.5h2M10.5 17.5h10" /><circle cx="10" cy="6.5" r="2.2" /><circle cx="15" cy="12" r="2.2" /><circle cx="8" cy="17.5" r="2.2" /></>,
  sound: <><path d="M3.5 9.5v5h3.5l5 4v-13l-5 4z" fill="currentColor" /><path d="M15.5 9a4.2 4.2 0 0 1 0 6M18.3 6.2a8.2 8.2 0 0 1 0 11.6" /></>,
  silent: <><path d="M3.5 9.5v5h3.5l5 4v-13l-5 4z" fill="currentColor" /><path d="m15.5 9.5 5 5M20.5 9.5l-5 5" /></>,
  piano: <><rect x="2.5" y="5.5" width="19" height="13" rx="1.8" /><path d="M7.25 13v5.5M12 13v5.5M16.75 13v5.5" /><path d="M7.25 5.5V13M12 5.5V13M16.75 5.5V13" strokeWidth="3.2" strokeLinecap="butt" /></>,
  import: <path d="M8 9.5H6a1.5 1.5 0 0 0-1.5 1.5v8A1.5 1.5 0 0 0 6 20.5h12a1.5 1.5 0 0 0 1.5-1.5v-8A1.5 1.5 0 0 0 18 9.5h-2M12 3v12M8.5 11.5 12 15l3.5-3.5" />,
  globe: <><circle cx="12" cy="12" r="8.5" /><path d="M3.5 12h17M12 3.5c5 5 5 12 0 17M12 3.5c-5 5-5 12 0 17M5.5 7.3c4 2 9 2 13 0M5.5 16.7c4-2 9-2 13 0" strokeWidth="1.4" /></>,
  eraser: <path d="m4 14.5 9.5-9.5a1.5 1.5 0 0 1 2.1 0l4 4a1.5 1.5 0 0 1 0 2.1L12 18.7a1.5 1.5 0 0 1-1 .4H8.5a1.5 1.5 0 0 1-1-.4L4 16.6a1.5 1.5 0 0 1 0-2.1ZM8.7 9.8l6 6" />,
  trash: <path d="M4 6.5h16M9 6.5V4.5h6v2M6 6.5 7 20h10l1-13.5M10 10.5v6M14 10.5v6" />,
  note: <><path d="M9 17.5V5.5l10.5-2v12" /><ellipse cx="6.6" cy="17.6" rx="2.6" ry="2.1" fill="currentColor" /><ellipse cx="17.1" cy="15.6" rx="2.6" ry="2.1" fill="currentColor" /></>,
  search: <><circle cx="10.5" cy="10.5" r="6" /><path d="m15 15 5 5" /></>,
  pencil: <path d="M4.5 19.5 5.6 15 15.7 4.9a1.6 1.6 0 0 1 2.3 0l1.1 1.1a1.6 1.6 0 0 1 0 2.3L9 18.4zM13.7 7l3.3 3.3" />,
  folder: <path d="M3.5 7A1.5 1.5 0 0 1 5 5.5h4l2 2.5h8a1.5 1.5 0 0 1 1.5 1.5v8A1.5 1.5 0 0 1 19 19H5a1.5 1.5 0 0 1-1.5-1.5z" />,
  newFolder: <path d="M3.5 7A1.5 1.5 0 0 1 5 5.5h4l2 2.5h8a1.5 1.5 0 0 1 1.5 1.5v8A1.5 1.5 0 0 1 19 19H5a1.5 1.5 0 0 1-1.5-1.5zM12 10.5v6M9 13.5h6" />,
  books: <path d="M4 4.5h4.5v15H4zM8.5 7H13v12.5H8.5zM14.2 7.6l3.8-1.2 3.6 11.9-3.8 1.2z" />,
  expand: <path d="M13.5 10.5 20 4M14.5 4H20v5.5M10.5 13.5 4 20M9.5 20H4v-5.5" />,
  shrink: <path d="M20.5 3.5 14 10M14 4.5V10h5.5M3.5 20.5 10 14M10 19.5V14H4.5" />,
  book: <path d="M12 6.5C10 5 7 4.5 3.5 4.8v13.4c3.5-.3 6.5.2 8.5 1.7 2-1.5 5-2 8.5-1.7V4.8C17 4.5 14 5 12 6.5v13.2" />,
  keys: <path d="M3.5 5.5h17v13h-17zM9.2 13v5.5M14.8 13v5.5M7.7 5.5V13h3V5.5M13.3 5.5V13h3V5.5" />,
  scroll: <path d="M7 16.5V5.5a2 2 0 0 0-4 0V8h4M5 3.5h10a2 2 0 0 1 2 2v8.5M20.5 16.5H10v2a2 2 0 0 1-3 1.7 2 2 0 0 1-1-1.7M8.5 20.5h10a2 2 0 0 0 2-2v-2M10.5 8H14M10.5 11.5H14" />,
  locate: <path d="M20 4 4 11l7 2 2 7z" fill="currentColor" />,
  close: <path d="m6 6 12 12M18 6 6 18" />,
  minus: <path d="M5.5 12h13" />,
  plus: <path d="M5.5 12h13M12 5.5v13" />,
} satisfies Record<string, ReactNode>

export type IconName = keyof typeof shapes

export const Icon = ({ name, size = 20 }: { name: IconName; size?: number }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9"
    strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">{shapes[name]}</svg>
)
