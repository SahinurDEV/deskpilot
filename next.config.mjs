/** The site is plain files, served by GitHub Pages under /deskpilot. */
const nextConfig = {
  output: "export",
  basePath: "/deskpilot",
  trailingSlash: true,
  images: { unoptimized: true },
};

export default nextConfig;
