export interface ThemePreset {
  id: string;
  label: string;
  description: string;
  tokens: Record<string, string>;
}

export const DEFAULT_THEME_TOKENS: Record<string, string> = {
  "--taut-bg": "#1a1d21",
  "--taut-rail-bg": "#121316",
  "--taut-sidebar-bg": "#191b1e",
  "--taut-surface": "#222529",
  "--taut-surface-hover": "#2c2e33",
  "--taut-accent": "#1d9bd1",
  "--taut-accent-soft": "rgba(29, 155, 209, 0.14)",
  "--taut-active-row": "#35373b",
  "--taut-green": "#007a5a",
  "--taut-green-hover": "#148567",
  "--taut-code": "#e8912d",
  "--taut-text": "#d1d2d3",
  "--taut-text-bright": "#f2f3f5",
  "--taut-muted": "#9a9da4",
  "--taut-subtle": "#72767e",
  "--taut-border": "#2b2d31",
  "--taut-border-strong": "#3f4248",
  "--taut-success": "#2bac76",
  "--taut-warning": "#e8912d",
  "--taut-danger": "#e01e5a",
};

export const THEME_PRESETS: ThemePreset[] = [
  {
    id: "taut-dark",
    label: "Slack Dark",
    description: "True monochrome dark Slack graphite",
    tokens: {
      "--taut-bg": "#1a1d21",
      "--taut-rail-bg": "#121316",
      "--taut-sidebar-bg": "#191b1e",
      "--taut-surface": "#222529",
      "--taut-surface-hover": "#2c2e33",
      "--taut-accent": "#1d9bd1",
      "--taut-active-row": "#35373b",
      "--taut-text": "#d1d2d3",
      "--taut-text-bright": "#f2f3f5",
      "--taut-muted": "#9a9da4",
      "--taut-border": "#2b2d31",
    },
  },
  {
    id: "slack-aubergine",
    label: "Aubergine",
    description: "Classic deep plum sidebar with dark canvas",
    tokens: {
      "--taut-bg": "#1a1d21",
      "--taut-rail-bg": "#1f0c21",
      "--taut-sidebar-bg": "#2b102d",
      "--taut-surface": "#222529",
      "--taut-surface-hover": "#3a1b3d",
      "--taut-accent": "#1d9bd1",
      "--taut-active-row": "#4a154b",
      "--taut-text": "#d1d2d3",
      "--taut-text-bright": "#ffffff",
      "--taut-muted": "#b4a3b5",
      "--taut-border": "#352236",
    },
  },
  {
    id: "taut-emerald",
    label: "Pitch Black",
    description: "OLED-deep neutral black with crisp contrast",
    tokens: {
      "--taut-bg": "#0f1012",
      "--taut-rail-bg": "#08090a",
      "--taut-sidebar-bg": "#121316",
      "--taut-surface": "#181a1e",
      "--taut-surface-hover": "#22252b",
      "--taut-accent": "#2bac76",
      "--taut-active-row": "#282b30",
      "--taut-text": "#d8dadd",
      "--taut-text-bright": "#ffffff",
      "--taut-muted": "#8e9299",
      "--taut-border": "#222428",
    },
  },
  {
    id: "paper-light",
    label: "Light",
    description: "Crisp daylight Slack workspace",
    tokens: {
      "--taut-bg": "#ffffff",
      "--taut-rail-bg": "#eceef1",
      "--taut-sidebar-bg": "#f6f7f9",
      "--taut-surface": "#f3f4f6",
      "--taut-surface-hover": "#e7e9ed",
      "--taut-accent": "#1264a3",
      "--taut-active-row": "#e2e5ea",
      "--taut-text": "#1d1c1d",
      "--taut-text-bright": "#111111",
      "--taut-muted": "#616061",
      "--taut-border": "#e1e3e6",
    },
  },
];

export function resolveThemeTokens(
  themeName: string,
  overrides: Record<string, string> | undefined,
): Record<string, string> {
  const preset =
    THEME_PRESETS.find((p) => p.id === themeName) ?? THEME_PRESETS[0]!;
  return {
    ...DEFAULT_THEME_TOKENS,
    ...preset.tokens,
    ...(overrides ?? {}),
  };
}
