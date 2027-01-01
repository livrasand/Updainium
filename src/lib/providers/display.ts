const knownHosts: Record<string, { name: string; icon: string }> = {
  "github.com": { name: "GitHub", icon: "github" },
  "gitlab.com": { name: "GitLab", icon: "gitlab" },
  "codeberg.org": { name: "Codeberg", icon: "codeberg" },
};

export function sourceDisplay(url: string): { name: string; icon: string | null } {
  const host = new URL(url).hostname.toLowerCase();
  return knownHosts[host] ?? { name: host, icon: null };
}
