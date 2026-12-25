// The website: static pages under `https://mrnolte.github.io/noesis/`, with a search that needs no server.
import starlight from "@astrojs/starlight";
import { defineConfig, passthroughImageService } from "astro/config";
import problems from "./src/problems.json" with { type: "json" };

export default defineConfig({
  site: "https://mrnolte.github.io",
  base: "/noesis",
  trailingSlash: "always",
  // The preview; a development build of the app links to it.
  server: { host: "127.0.0.1", port: 4321 },
  image: { service: passthroughImageService() },
  integrations: [
    starlight({
      title: "Noesis",
      description: "Noesis is a desktop IDE for OWL 2 ontologies.",
      logo: { src: "./public/favicon.svg", alt: "" },
      customCss: ["./src/styles/theme.css"],
      social: [{ icon: "github", label: "GitHub", href: "https://github.com/mrnolte/noesis" }],
      sidebar: [
        { label: "Reference", items: ["reference/settings", "reference/shortcuts"] },
        { label: "Problems", items: [{ slug: "problems", label: "All Problems" }, ...problems.map((group) => ({ ...group, collapsed: true }))] },
      ],
    }),
  ],
});
