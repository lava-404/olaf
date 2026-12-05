// Prints the path of a Chromium binary for TESTS (npm-packaged build; works where Playwright's CDN is blocked).
import chromium from "@sparticuz/chromium";
console.log(await chromium.executablePath());
