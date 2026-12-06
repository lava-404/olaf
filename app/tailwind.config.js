/** @type {import('tailwindcss').Config} */
module.exports = {
  content: ["./app/**/*.{ts,tsx}", "./components/**/*.{ts,tsx}"],
  theme: { extend: {
    colors: { accent: "#01D6CE", bg: "#0b0d10", panel: "#12151a", line: "#1f242c", muted: "#8a94a3", ink: "#e6e9ee" },
    fontFamily: { sans: ["ui-sans-serif", "system-ui", "-apple-system", "Segoe UI", "sans-serif"], mono: ["ui-monospace", "SFMono-Regular", "Menlo", "monospace"] },
  } },
  plugins: [],
};
