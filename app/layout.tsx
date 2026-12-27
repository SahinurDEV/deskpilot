import type { Metadata, Viewport } from "next";
import { Inter } from "next/font/google";
import type { ReactNode } from "react";
import { Footer } from "@/components/Footer";
import { Header } from "@/components/Header";
import { SITE } from "@/lib/site";
import "./globals.css";

const inter = Inter({ subsets: ["latin"], display: "swap" });

export const metadata: Metadata = {
  metadataBase: new URL(new URL(SITE).origin),
  title: { default: "DeskPilot: let your AI app work on your Windows PC", template: "%s | DeskPilot" },
  description:
    "DeskPilot lets Claude, Cursor, Codex, Gemini CLI and VS Code see and use your Windows PC through MCP. It has its own pointer, asks before deleting, and needs no API key.",
  applicationName: "DeskPilot",
  keywords: [
    "DeskPilot",
    "MCP server",
    "computer use",
    "desktop automation",
    "Claude Desktop",
    "Claude Code",
    "Cursor",
    "Codex",
    "Gemini CLI",
    "Windows",
    "AI agent",
  ],
  robots: { index: true, follow: true },
};

export const viewport: Viewport = { themeColor: "#2F9BFF", width: "device-width", initialScale: 1 };

export default function RootLayout({ children }: { children: ReactNode }) {
  return (
    <html lang="en">
      <body className={inter.className}>
        <a className="skip" href="#main">
          Skip to the content
        </a>
        <Header />
        <main id="main">{children}</main>
        <Footer />
      </body>
    </html>
  );
}
