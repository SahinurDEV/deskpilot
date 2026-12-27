export const SITE = "https://sahinurdev.github.io/deskpilot";
export const REPO = "https://github.com/SahinurDEV/deskpilot";
export const ZIP = `${REPO}/releases/latest/download/deskpilot-windows-x64.zip`;
export const ONE_LINE =
  "irm https://raw.githubusercontent.com/SahinurDEV/deskpilot/main/scripts/get.ps1 | iex";
export const VERSION = "0.5.0";
export const CURSOR =
  "cursor://anysphere.cursor-deeplink/mcp/install?name=deskpilot&config=eyJjb21tYW5kIjoiY21kIiwiYXJncyI6WyIvYyIsIiVMT0NBTEFQUERBVEElXFxQcm9ncmFtc1xcRGVza1BpbG90XFxkZXNrcGlsb3QuZXhlIiwibWNwIl19";

export const NAV = [
  { href: "/install/", label: "Install" },
  { href: "/docs/", label: "Docs" },
  { href: "/remote/", label: "Remote access" },
  { href: "/safety/", label: "Safety" },
  { href: "/help/", label: "Help" },
];

import type { Metadata } from "next";

/** The head of one page: title, description, canonical address, share card. */
export function meta(path: string, title: string, description: string): Metadata {
  const url = `${SITE}${path}`;
  return {
    title,
    description,
    alternates: { canonical: url },
    openGraph: { title, description, url, siteName: "DeskPilot", type: "website" },
    twitter: { card: "summary_large_image", title, description },
  };
}
