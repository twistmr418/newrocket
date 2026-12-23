/** Small drawings of each kind of part, for the parts list. */
const D: Record<string, string> = {
  nosecone: `<path d="M8 1.500c2.3 3 3.5 6.6 3.5 12h-7c0-5.4 1.2-9 3.5-12z"/>`,
  bodytube: `<path d="M4.5 3.500v9M11.5 3.500v9"/><ellipse cx="8" cy="3.5" rx="3.5" ry="1.5"/><path d="M4.5 12.500c0 .8 1.6 1.5 3.5 1.500s3.5-.7 3.5-1.5"/>`,
  transition: `<path d="M5.5 3h5l2.5 10H3z"/>`,
  innertube: `<path d="M4 2.500v11M12 2.500v11" opacity=".45"/><path d="M6.2 3.500h3.600v9H6.200z"/>`,
  tubecoupler: `<path d="M4 2v3M12 2v3M4 11v3M12 11v3" opacity=".45"/><path d="M5 4.500h6v7H5z"/>`,
  centeringring: `<ellipse cx="8" cy="8" rx="6" ry="4"/><ellipse cx="8" cy="8" rx="2.7" ry="1.7"/>`,
  bulkhead: `<ellipse cx="8" cy="7" rx="6" ry="3.5"/><path d="M2 7v2c0 1.9 2.7 3.5 6 3.500S14 10.9 14 9V7"/>`,
  engineblock: `<ellipse cx="8" cy="5.5" rx="5" ry="2.2"/><ellipse cx="8" cy="5.5" rx="2" ry=".8"/><path d="M3 5.500v5c0 1.2 2.2 2.2 5 2.200s5-1 5-2.200v-5"/>`,
  fins: `<path d="M4 2.500v11M4 5l7.5 4v4.500L4 12z"/>`,
  tubefinset: `<circle cx="8" cy="8" r="2.3"/><circle cx="8" cy="3.3" r="1.7"/><circle cx="3.9" cy="10.3" r="1.7"/><circle cx="12.1" cy="10.3" r="1.7"/>`,
  launchlug: `<path d="M5.5 2v12" opacity=".45"/><path d="M7.5 5h3.500v6H7.500z"/>`,
  railbutton: `<path d="M5 2v12" opacity=".45"/><path d="M5 6.500h2.500v3H5M7.5 5h2v6h-2z"/>`,
  parachute: `<path d="M2 7.500a6 5.5 0 0 1 12 0zM2 7.5 8 14l6-6.500M6 7.5 8 14l2-6.5"/>`,
  streamer: `<path d="M4 2.500c4 1.5-2 3.5 2 5.500s-1 4 3 5.500M8 2.500c4 1.5-2 3.5 2 5.500s-1 4 3 5.5"/>`,
  shockcord: `<path d="M3 13c0-4 5-2.5 5-5s-4-2-4-4 4-2.5 8-1"/>`,
  masscomponent: `<path d="M4.5 6h7l1.5 7.500H3zM6.3 6a1.7 1.7 0 1 1 3.4 0"/>`,
  stage: `<path d="M8 1.500c1.6 1.8 2.5 4 2.5 7v5h-5v-5c0-3 .9-5.2 2.5-7zM5.5 10 3 13.500h2.500M10.5 10l2.5 3.500h-2.5"/>`,
  podset: `<path d="M6.5 2h3v12h-3zM2 6h2v6H2zM12 6h2v6h-2z"/>`,
  print: `<path d="M8 2l5.5 3v6L8 14l-5.5-3V5zM2.5 5 8 8l5.5-3M8 8v6"/>`,
};

export function partIcon(kind: string, printed = false): string {
  const k = printed ? "print" : kind === "parallelstage" ? "podset" : /finset$/.test(kind) && kind !== "tubefinset" ? "fins" : kind;
  return `<svg class="pi" viewBox="0 0 16 16" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.1" stroke-linejoin="round" stroke-linecap="round" aria-hidden="true">${D[k] ?? D.masscomponent}</svg>`;
}
