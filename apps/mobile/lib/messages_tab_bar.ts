import { isTabActive, tabSegmentIndex } from "@/lib/get_active_tab_route_key";
import { floraTabBarHiddenStyle, floraTabBarStyle } from "@/lib/theme";

// SDK 56: expo-router запрещает прямой импорт из @react-navigation/native.
// Локально воспроизводим getFocusedRouteNameFromRoute (имя активного дочернего
// маршрута на один уровень вложенности) без зависимости от react-navigation.
type NestedRouteState = {
  index?: number;
  routes?: ReadonlyArray<{ name?: string }>;
};
type FocusableRoute = {
  state?: NestedRouteState;
  params?: { screen?: unknown };
};

function focusedChildRouteName(route: FocusableRoute | undefined): string | undefined {
  const state = route?.state;
  if (state?.routes && state.routes.length > 0) {
    const index = typeof state.index === "number" ? state.index : 0;
    return state.routes[index]?.name;
  }
  const screen = route?.params?.screen;
  return typeof screen === "string" ? screen : undefined;
}

/** Вложенный тред: /messages/<id> — сегмент после активной вкладки «messages». */
export function isMessagesInThread(segments: readonly string[]): boolean {
  if (!isTabActive(segments, "messages")) {
    return false;
  }
  const idx = tabSegmentIndex(segments);
  const nested = segments[idx + 1];
  return nested !== undefined && nested !== "index";
}

export function isMessagesInThreadPath(pathname: string): boolean {
  return /^\/messages\/[^/]+/.test(pathname.replace(/\/$/, ""));
}

/**
 * Открыт ли экран треда (маршрут `[conversationUuid]`). Поверхность треда —
 * полный экран чата: таб-бар не рендерится, compose-док живёт у низа сам.
 * Проверка по маршруту, а не по progress: progress может быть сброшен извне
 * (activity-return), маршрут при этом остаётся открытым.
 */
export function isMessagesThreadSurface(args: {
  segments: readonly string[];
  pathname: string;
}): boolean {
  return isMessagesInThread(args.segments) || isMessagesInThreadPath(args.pathname);
}

/** Tab bar для вкладки «Сообщения»: скрыт внутри треда, виден на списке диалогов. */
export function messagesTabBarStyleForRoute(
  route: FocusableRoute | undefined,
  bottomInset: number,
) {
  const routeName = focusedChildRouteName(route) ?? "index";
  const inThread = routeName !== "index";
  return inThread ? floraTabBarHiddenStyle(bottomInset) : floraTabBarStyle(bottomInset);
}

export function applyMessagesTabBarHidden(
  navigation: { getParent: () => { setOptions: (o: object) => void } | undefined },
  bottomInset: number,
  hidden: boolean,
): void {
  navigation.getParent()?.setOptions({
    tabBarStyle: hidden ? floraTabBarHiddenStyle(bottomInset) : floraTabBarStyle(bottomInset),
  });
}
