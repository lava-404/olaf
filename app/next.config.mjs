/** Static export: the UI is plain files loaded by Tauri; no Node server exists at runtime. */
const nextConfig = { output: "export", images: { unoptimized: true }, trailingSlash: true, reactStrictMode: true, poweredByHeader: false };
export default nextConfig;
