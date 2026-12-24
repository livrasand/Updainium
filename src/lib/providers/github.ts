import type { Provider } from "./types.ts";
import { createReference, normalizeRelease } from "./shared.ts";

export const githubProvider: Provider = {
  id: "github",
  match(url) {
    return url.hostname.toLowerCase() === "github.com";
  },
  reference(url) {
    const parts = url.pathname.split("/").filter(Boolean);
    return createReference(url.hostname.toLowerCase(), url.origin, parts.slice(0, 2), "github");
  },
  repoApiUrl(reference) {
    return `https://api.github.com/repos/${reference.repositoryPath}`;
  },
  releaseApiUrls(reference, channel) {
    if (channel === "pre-release") {
      return [`https://api.github.com/repos/${reference.repositoryPath}/releases`];
    }
    return [`https://api.github.com/repos/${reference.repositoryPath}/releases/latest`];
  },
  releasesApiUrls(reference) {
    return [`https://api.github.com/repos/${reference.repositoryPath}/releases?per_page=30`];
  },
  releaseByTagApiUrls(reference, tag) {
    return [`https://api.github.com/repos/${reference.repositoryPath}/releases/tags/${encodeURIComponent(tag)}`];
  },
  normalize: normalizeRelease,
};