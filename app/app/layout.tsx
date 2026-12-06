import "./globals.css";
import type { Metadata } from "next";
import { Shell } from "@/components/shell";
export const metadata: Metadata = { title: "olaf", description: "Local-first job application agent" };
export default function RootLayout({ children }: { children: React.ReactNode }) {
  return (<html lang="en"><body><Shell>{children}</Shell></body></html>);
}
