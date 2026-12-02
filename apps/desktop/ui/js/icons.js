// Hand-drawn 24px stroke icons (original to Torque; no third-party set).
const p = (d, extra = "") =>
  `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"${extra}>${d}</svg>`;

export const icons = {
  overview: p('<rect x="3" y="3" width="7.5" height="9" rx="1.5"/><rect x="13.5" y="3" width="7.5" height="5" rx="1.5"/><rect x="13.5" y="11" width="7.5" height="10" rx="1.5"/><rect x="3" y="15" width="7.5" height="6" rx="1.5"/>'),
  rig: p('<path d="M3 12h4l2.5-6 5 12L17 12h4"/>'),
  proof: p('<path d="M9 3h6"/><path d="M10 3v6.5L4.8 18.2A2 2 0 0 0 6.5 21h11a2 2 0 0 0 1.7-2.8L14 9.5V3"/><path d="M7.5 15h9"/>'),
  clean: p('<path d="M4 7h16"/><path d="M9 7V4.5A1.5 1.5 0 0 1 10.5 3h3A1.5 1.5 0 0 1 15 4.5V7"/><path d="M6 7l1 12.5A1.5 1.5 0 0 0 8.5 21h7a1.5 1.5 0 0 0 1.5-1.5L18 7"/><path d="M10 11v6M14 11v6"/>'),
  history: p('<path d="M3.5 12a8.5 8.5 0 1 0 2.6-6.1"/><path d="M3 4v4.5h4.5"/><path d="M12 7.5V12l3 2"/>'),
  undo: p('<path d="M9 14L4 9l5-5"/><path d="M4 9h10.5a5.5 5.5 0 0 1 0 11H11"/>'),
  activity: p('<path d="M4 6h16M4 12h10M4 18h7"/>'),
  close: p('<path d="M6 6l12 12M18 6L6 18"/>'),
  check: p('<path d="M5 12.5l4.5 4.5L19 7.5"/>'),
  alert: p('<path d="M12 3.5L2.8 19.5a1 1 0 0 0 .9 1.5h16.6a1 1 0 0 0 .9-1.5L12 3.5z"/><path d="M12 10v4.5M12 17.5v.01"/>'),
  info: p('<circle cx="12" cy="12" r="9"/><path d="M12 11v5.5M12 7.8v.01"/>'),
  help: p('<circle cx="12" cy="12" r="9"/><path d="M9.6 9.3a2.5 2.5 0 0 1 4.8 1c0 1.7-2.4 2.2-2.4 3.7M12 17v.01"/>'),
  shield: p('<path d="M12 3l7.5 3v5.5c0 4.6-3.2 8.4-7.5 9.5-4.3-1.1-7.5-4.9-7.5-9.5V6L12 3z"/><path d="M8.8 12l2.2 2.2 4.2-4.4"/>'),
  monitor: p('<rect x="3" y="4" width="18" height="12" rx="1.5"/><path d="M9 20h6M12 16v4"/>'),
  power: p('<path d="M12 3v8"/><path d="M6.6 6.5a7.5 7.5 0 1 0 10.8 0"/>'),
  archive: p('<rect x="3" y="4" width="18" height="5" rx="1"/><path d="M5 9v10a1.5 1.5 0 0 0 1.5 1.5h11A1.5 1.5 0 0 0 19 19V9"/><path d="M10 13h4"/>'),
  file: p('<path d="M14 3H7a1.5 1.5 0 0 0-1.5 1.5v15A1.5 1.5 0 0 0 7 21h10a1.5 1.5 0 0 0 1.5-1.5V7.5L14 3z"/><path d="M14 3v4.5h4.5"/>'),
  arrow: p('<path d="M5 12h14M13 6l6 6-6 6"/>'),
  chevron: p('<path d="M9 6l6 6-6 6"/>'),
  play: p('<path d="M7 4.5v15l12-7.5-12-7.5z"/>'),
  refresh: p('<path d="M20 11a8 8 0 0 0-14.5-4.5L3.5 9"/><path d="M3.5 4v5h5"/><path d="M4 13a8 8 0 0 0 14.5 4.5l2-2.5"/><path d="M20.5 20v-5h-5"/>'),
  dot: p('<circle cx="12" cy="12" r="3.5" fill="currentColor"/>'),
  sim: p('<path d="M12 3l8 4.5v9L12 21l-8-4.5v-9L12 3z"/><path d="M12 12l8-4.5M12 12v9M12 12L4 7.5"/>'),
  question: p('<circle cx="12" cy="12" r="9" stroke-dasharray="2.5 2.5"/><path d="M12 8v5M12 16v.01"/>'),
};

// Brand mark: a ring with a torque arrow. Original design.
export const brandMark = `<svg class="brand-mark" viewBox="0 0 32 32" aria-hidden="true">
  <rect width="32" height="32" rx="9" fill="#1b2029"/>
  <circle cx="16" cy="16" r="8.5" fill="none" stroke="#343d4b" stroke-width="2.6"/>
  <path d="M16 7.5a8.5 8.5 0 0 1 8.3 10.3" fill="none" stroke="#ff7a1a" stroke-width="2.6" stroke-linecap="round"/>
  <path d="M21.2 17.4l3.1 1.6 1.4-3.3" fill="none" stroke="#ff7a1a" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/>
  <circle cx="16" cy="16" r="2.4" fill="#e8ecf2"/>
</svg>`;
