export { FLORA_ROUTE_OPACITY_HOLD, floraRouteKeyframeEasing } from "@/lib/flora_route_easing";
import { floraMotion } from "@/lib/theme";

/** duration + delay + запас; держать в sync с fade вкладок / ENERGETIC_OPEN_MS. */
export const floraRouteTransitionClearMs =
  floraMotion.tabTransitionDurationMs + floraMotion.tabTransitionDelayMs + 50;
