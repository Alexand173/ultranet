import path from "node:path";

// Where the Games service answers for the site. With the portal's base set to the
// empty string, the browser calls this origin and this rewrite carries the request
// to the API origin server-side: no preflight, no CORS, one origin for the page.
const GAMES_API_ORIGIN = process.env.GAMES_API_ORIGIN ?? "https://api.ultranetwork.cc";

/** @type {import('next').NextConfig} */
const nextConfig = {
  async rewrites() {
    return [
      // Next generates /favicon.ico only from a binary app/favicon.ico. The mark
      // is an SVG, so point the conventional crawler path at it instead of 404ing.
      { source: "/favicon.ico", destination: "/icon.svg" },
      // The game routes the portal reads and writes. Same origin for the browser;
      // proxied to the API origin for the service.
      { source: "/api/games/:path*", destination: `${GAMES_API_ORIGIN}/api/games/:path*` },
      // The one AppChain read the portal depends on: which chains exist and who owns them.
      // Deliberately this exact path and no other AppChain route.
      { source: "/api/appchain/overview", destination: `${GAMES_API_ORIGIN}/api/appchain/overview` },
    ];
  },
  images: {
    remotePatterns: [
      {
        protocol: "https",
        hostname: "images.unsplash.com",
        pathname: "/**",
      },
    ],
  },
  webpack(config) {
    config.resolve.alias = {
      ...(config.resolve.alias ?? {}),
      "@": path.resolve(process.cwd(), "src"),
    };

    return config;
  },
};

export default nextConfig;
