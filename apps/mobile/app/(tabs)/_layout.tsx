import { renderChatPushTabBar } from "@/components/chat_push_tab_bar";
import { ChatSurfaceRestorer } from "@/components/chat_surface_restorer";
import { FloraTabBarBackground } from "@/components/flora_tab_bar_background";
import { FeedLightboxProvider } from "@/components/feed/feed_lightbox_host";
import { HamburgerMenuProvider } from "@/components/hamburger_menu_provider";
import { SignalsTabBarIcon } from "@/components/signals_tab_bar_icon";
import { TabBarIconWithBadge } from "@/components/tab_bar_icon_with_badge";
import {
  TabBarFeedIcon,
  TabBarMessagesIcon,
  TabBarMusicIcon,
  TabBarNotificationsIcon,
  TabBarProfileIcon,
} from "@/components/tabbar/tab_bar_nav_icons";
import { MusicMiniPlayer } from "@/components/music_mini_player";
import { useTabRouteTransition } from "@/components/tab_route_transition";
import { useFloraTheme } from "@/lib/flora_theme_provider";
import { isTabActive, isTabRoot } from "@/lib/get_active_tab_route_key";
import { isMessagesInThreadPath, messagesTabBarStyleForRoute } from "@/lib/messages_tab_bar";
import { useIdleCommunitiesTabPreload } from "@/lib/communities_tab_preload";
import { useIdleContributeTabPreload } from "@/lib/contribute_tab_preload";
import { useIdleMessagesTabPreload } from "@/lib/messages_tab_preload";
import { useIdleMusicTabPreload } from "@/lib/music_tab_preload";
import { useIdleNotificationsTabPreload } from "@/lib/notifications_tab_preload";
import { useIdlePeopleTabPreload } from "@/lib/people_tab_preload";
import { useIdleProfileTabPreload } from "@/lib/profile_tab_preload";
import { useIdleSettingsTabPreload } from "@/lib/settings_tab_preload";
import { useFloraReduceMotion } from "@/lib/use_flora_reduce_motion";
import { floraColors, floraTabBarStyle } from "@/lib/theme";
import { router, Tabs, usePathname, useSegments } from "expo-router";
import { useMemo } from "react";
import { StyleSheet, View } from "react-native";
import { useSafeAreaInsets } from "react-native-safe-area-context";

/**
 * Фон под навигатором. Живёт отдельно от `TabsLayout`: смена темы не должна
 * перерисовывать `<Tabs>` со всеми дескрипторами экранов.
 */
function TabsThemedBackdrop() {
  useFloraTheme();
  return (
    <View
      pointerEvents="none"
      style={[styles.backdrop, { backgroundColor: floraColors.bg }]}
    />
  );
}

export default function TabsLayout() {
  const insets = useSafeAreaInsets();
  const tabBarBottomInset = Math.max(insets.bottom, 8);
  const reduceMotion = useFloraReduceMotion();
  const pathname = usePathname();
  const segments = useSegments();
  useIdleMessagesTabPreload(segments);
  useIdleNotificationsTabPreload(segments);
  useIdleProfileTabPreload(segments);
  useIdleMusicTabPreload(segments);
  useIdlePeopleTabPreload(segments);
  useIdleCommunitiesTabPreload(segments);
  useIdleSettingsTabPreload(segments);
  useIdleContributeTabPreload(segments);
  const { screenListeners, overlay } = useTabRouteTransition(reduceMotion, tabBarBottomInset);

  const screenOptions = useMemo(
    () => ({
      animation: "none" as const,
      freezeOnBlur: true,
      tabBarStyle: floraTabBarStyle(tabBarBottomInset),
      tabBarBackground: () => <FloraTabBarBackground />,
      tabBarShowLabel: false,
      tabBarIconStyle: styles.tabBarIcon,
      /** Прозрачная сцена: фон даёт `TabsThemedBackdrop`, экраны красят свои корни. */
      sceneStyle: { backgroundColor: "transparent" as const },
      tabBarItemStyle: styles.tabBarItem,
    }),
    [tabBarBottomInset],
  );

  return (
    <HamburgerMenuProvider>
      <FeedLightboxProvider>
        <View style={styles.tabsRoot}>
        <TabsThemedBackdrop />
        <Tabs
          detachInactiveScreens={false}
          screenListeners={screenListeners}
          screenOptions={screenOptions}
          tabBar={renderChatPushTabBar}
        >
          <Tabs.Screen
            name="feed"
            listeners={{
              tabPress: (e) => {
                if (!isTabActive(segments, "feed")) {
                  return;
                }
                e.preventDefault();
                if (isTabRoot(segments, "feed")) {
                  return;
                }
                router.replace("/(tabs)/feed");
              },
            }}
            options={{
              title: "Лента",
              tabBarAccessibilityLabel: "Лента",
              headerShown: false,
              tabBarIcon: ({ size, focused }) => (
                <TabBarIconWithBadge>
                  <TabBarFeedIcon focused={focused} size={size} />
                </TabBarIconWithBadge>
              ),
            }}
          />
          <Tabs.Screen
            name="music"
            options={{
              title: "Музыка",
              tabBarAccessibilityLabel: "Музыка",
              headerShown: false,
              tabBarIcon: ({ size, focused }) => (
                <TabBarIconWithBadge>
                  <TabBarMusicIcon focused={focused} size={size} />
                </TabBarIconWithBadge>
              ),
            }}
          />
          <Tabs.Screen
            name="messages"
            listeners={{
              tabPress: (e) => {
                if (!isTabActive(segments, "messages")) {
                  return;
                }
                e.preventDefault();
                if (isTabRoot(segments, "messages") && !isMessagesInThreadPath(pathname)) {
                  return;
                }
                router.replace("/(tabs)/messages");
              },
            }}
            options={({ route }) => ({
              title: "Сообщения",
              tabBarAccessibilityLabel: "Сообщения",
              headerShown: false,
              tabBarStyle: messagesTabBarStyleForRoute(route, tabBarBottomInset),
              tabBarIcon: ({ size, focused }) => (
                <SignalsTabBarIcon badgeKey="messagesUnread">
                  <TabBarMessagesIcon focused={focused} size={size} />
                </SignalsTabBarIcon>
              ),
            })}
          />
          <Tabs.Screen
            name="notifications/index"
            options={{
              title: "Уведомления",
              tabBarAccessibilityLabel: "Уведомления",
              headerShown: false,
              tabBarIcon: ({ size, focused }) => (
                <SignalsTabBarIcon badgeKey="notificationsUnread">
                  <TabBarNotificationsIcon focused={focused} size={size} />
                </SignalsTabBarIcon>
              ),
            }}
          />
          <Tabs.Screen
            name="people"
            options={{
              href: null,
              headerShown: false,
            }}
          />
          <Tabs.Screen
            name="communities"
            options={{
              href: null,
              headerShown: false,
            }}
          />
          <Tabs.Screen
            name="contribute"
            options={{
              href: null,
              headerShown: false,
            }}
          />
          <Tabs.Screen
            name="settings"
            options={{
              href: null,
              headerShown: false,
            }}
          />
          <Tabs.Screen
            name="profile"
            listeners={{
              tabPress: (e) => {
                if (!isTabActive(segments, "profile")) {
                  return;
                }
                e.preventDefault();
                if (isTabRoot(segments, "profile")) {
                  return;
                }
                router.replace("/(tabs)/profile");
              },
            }}
            options={{
              title: "Профиль",
              tabBarAccessibilityLabel: "Профиль",
              headerShown: false,
              tabBarIcon: ({ size, focused }) => (
                <TabBarIconWithBadge>
                  <TabBarProfileIcon focused={focused} size={size} />
                </TabBarIconWithBadge>
              ),
            }}
          />
        </Tabs>
        <MusicMiniPlayer />
        {overlay}
        {/* Восстановление поверхности чата после системных activity (пикер фото).
            Живёт здесь, а не в Messages: холодный старт после смерти процесса
            попадает на ленту, и вкладка Messages ещё не смонтирована. */}
        <ChatSurfaceRestorer />
        </View>
      </FeedLightboxProvider>
    </HamburgerMenuProvider>
  );
}

const styles = StyleSheet.create({
  tabsRoot: {
    flex: 1,
  },
  backdrop: {
    position: "absolute",
    top: 0,
    left: 0,
    right: 0,
    bottom: 0,
  },
  tabBarItem: {
    paddingVertical: 0,
    justifyContent: "center",
  },
  tabBarIcon: {
    overflow: "visible",
  },
});
