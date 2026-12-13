if (import.meta.env.DEV) {
  const issued = ((globalThis as { litIssuedWarnings?: Set<string> }).litIssuedWarnings ??= new Set<string>());
  issued.add("dev-mode");
}
export {};
