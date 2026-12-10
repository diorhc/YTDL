import { ThemeProvider as NextThemeProvider } from "next-themes";

export function ThemeProvider({ children }: { children: React.ReactNode }) {
  return (
    <NextThemeProvider
      attribute="class"
      defaultTheme="system"
      enableSystem
      // Switching theme must not animate every color with transition-all.
      disableTransitionOnChange
    >
      {children}
    </NextThemeProvider>
  );
}
