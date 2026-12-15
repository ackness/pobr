const corpus = 'examples/reference-builds/current/builds';

export const smokeBuild = 'user-2026-12-14-sorceress-chronomancer-ice-nova-b3502949c4dc';

// Keep the runtime and performance probes small and exercise different builds.
export const probeBuilds = [
  smokeBuild,
  'user-2026-12-14-duelist-knight-frost-bomb-19843ddc0937',
  'user-2026-12-14-duelist-master-at-arms-sunder-5176f46f8275',
];

export const buildCodePath = name => `${corpus}/${name}/code.txt`;
