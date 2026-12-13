
declare module "occt-import-js" {
  const init: (opts?: { locateFile?: (path: string) => string }) => Promise<unknown>;
  export default init;
}

declare module "*.wasm?url" {
  const url: string;
  export default url;
}
