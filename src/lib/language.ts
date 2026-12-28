import { api } from "./api";
import { savePages } from "./page";
import { type Language, saveSettings } from "./settings";
import type { Screen } from "./state";

const RETURN = "return-to";

/** Перемикає мову. Сторінка завантажується наново, тож спершу дописуємо незбережене. */
export async function changeLanguage(language: Language, screen: Screen) {
  await savePages();
  await api.setLanguage(language);
  saveSettings({ language });
  sessionStorage.setItem(RETURN, screen);
  location.reload();
}

/** Екран, з якого почати: після зміни мови — той самий, де її змінили. */
export function startScreen(): Screen {
  const screen = sessionStorage.getItem(RETURN) as Screen | null;
  sessionStorage.removeItem(RETURN);
  return screen ?? "home";
}
