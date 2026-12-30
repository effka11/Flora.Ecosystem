import { useFloraTheme } from "@/lib/flora_theme_provider";
import { liveGridStyles } from "@/lib/live_grid_styles";
import { Ionicons } from "@expo/vector-icons";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useCallback, useMemo, useRef, useState } from "react";
import {
  ActivityIndicator,
  Modal,
  Pressable,
  StyleSheet,
  Text,
  View,
  type LayoutChangeEvent,
} from "react-native";
import { Pressable as GesturePressable } from "react-native-gesture-handler";
import {
  cancelAnimation,
  runOnUI,
  useSharedValue,
} from "react-native-reanimated";
import { useSafeAreaInsets } from "react-native-safe-area-context";
import { FloraTabLabel, floraTabChrome } from "@/components/chrome/flora_tab_label";
import { FLORA_TAB_STRIP_PAD_X } from "@/components/chrome/flora_tab_chip_strip";
import { TabPagerTrack } from "@/components/chrome/tab_pager";
import {
  BlendedSearchTabIndicator,
  SyncIndexTabIndicator,
  SyncPagerTabIndicator,
  TabIndicatorBridgeProvider,
} from "@/components/chrome/tab_indicator_bridge";
import {
  AddTrackSection,
  MusicSearchResults,
  MyMusicSection,
  RecommendationsSection,
} from "@/components/music/music_sections";
import {
  MUSIC_UPLOAD_TABS,
  type MusicBrowseTab,
  type MusicUploadTab,
} from "@/components/music/music_tab_bar";
import { SEARCH_SUGGESTION_TAGS } from "@/components/search_suggestion_tags";
import { TabScreenHeader } from "@/components/tab_screen_header";
import { ENERGETIC_OPEN_EASING, ENERGETIC_OPEN_MS, settleEnergetic } from "@/lib/energetic_settle";
import {
  fetchMusicLibraryQuery,
  fetchMusicPlaylistsQuery,
  MUSIC_LIBRARY_QUERY_KEY,
  MUSIC_PLAYLISTS_QUERY_KEY,
} from "@/lib/music/music_index_queries";
import { mapMusicTracksDto, mapPlaylistSummaryDto } from "@/lib/music/music_models";
import { useSPx } from "@/lib/flora_grid_provider";
import { floraColors, floraSpacing, floraTabBarContentPadding, kegl, sPx, tracking } from "@/lib/theme";
import { bindChipStripBusy, usePagerBusyFlags } from "@/lib/use_pager_busy_flags";
import { useTabPager } from "@/lib/use_tab_pager";

type TabLayout = { x: number; width: number };

function browseTabIndex(tab: MusicBrowseTab) {
  return tab === "recommendations" ? 0 : 1;
}

function uploadTabIndex(tab: MusicUploadTab) {
  return tab === "forSelf" ? 0 : 1;
}

type MusicPaneProps = {
  tab: MusicBrowseTab;
  pageWidth: number;
  tracks: ReturnType<typeof mapMusicTracksDto>;
  playlists: ReturnType<typeof mapPlaylistSummaryDto>[];
  refreshing: boolean;
  onRefresh: () => void;
  overScrollMode: "auto" | "never";
};

function MusicPane({
  tab,
  pageWidth,
  tracks,
  playlists,
  refreshing,
  onRefresh,
  overScrollMode,
}: MusicPaneProps) {
  return (
    <View style={[styles.page, { width: pageWidth }]}>
      {tab === "recommendations" ? (
        <RecommendationsSection overScrollMode={overScrollMode} />
      ) : (
        <MyMusicSection
          tracks={tracks}
          playlists={playlists}
          refreshing={refreshing}
          onRefresh={onRefresh}
          overScrollMode={overScrollMode}
        />
      )}
    </View>
  );
}

export default function MusicScreen() {
  useFloraTheme();
  const sp = useSPx();
  const insets = useSafeAreaInsets();
  const queryClient = useQueryClient();
  const uploadLineProgress = useSharedValue(0);
  const uploadTabProgress = useSharedValue(0);

  const [search, setSearch] = useState("");
  const [searchTagId, setSearchTagId] = useState<string>(SEARCH_SUGGESTION_TAGS.music[0].id);
  const holdSearchFocusRef = useRef<(() => void) | null>(null);
  const [searchDismissEpoch, setSearchDismissEpoch] = useState(0);
  const bumpSearchDismiss = useCallback(() => {
    setSearchDismissEpoch((n) => n + 1);
  }, []);
  const pagerGenRef = useRef(0);
  const { reportTouch, reportPager, reportStrip } = usePagerBusyFlags();
  const chipStripBusy = useMemo(
    () => bindChipStripBusy(reportTouch, reportStrip, bumpSearchDismiss),
    [bumpSearchDismiss, reportStrip, reportTouch],
  );
  const [searchChromeOpen, setSearchChromeOpen] = useState(false);
  const [activeTab, setActiveTab] = useState<MusicBrowseTab>("recommendations");
  const [addTrackOpen, setAddTrackOpen] = useState(false);
  const [uploadTab, setUploadTab] = useState<MusicUploadTab>("forSelf");
  const [tabLayouts, setTabLayouts] = useState<Record<MusicBrowseTab, TabLayout | null>>({
    recommendations: null,
    myMusic: null,
  });
  const [uploadLayouts, setUploadLayouts] = useState<Record<MusicUploadTab, TabLayout | null>>({
    forSelf: null,
    forPlatform: null,
  });
  const listPaddingBottom = floraTabBarContentPadding(Math.max(insets.bottom, sPx(8)));

  const libraryQuery = useQuery({
    queryKey: MUSIC_LIBRARY_QUERY_KEY,
    queryFn: fetchMusicLibraryQuery,
    refetchOnMount: false,
  });

  const playlistsQuery = useQuery({
    queryKey: MUSIC_PLAYLISTS_QUERY_KEY,
    queryFn: fetchMusicPlaylistsQuery,
    refetchOnMount: false,
  });

  const tracks = libraryQuery.data ?? [];
  const playlists = playlistsQuery.data ?? [];
  const hasSearch = search.trim().length > 0;
  const loading = libraryQuery.isLoading || playlistsQuery.isLoading;
  const refreshing = libraryQuery.isFetching || playlistsQuery.isFetching;

  const refreshMusic = useCallback(() => {
    void queryClient.invalidateQueries({ queryKey: MUSIC_LIBRARY_QUERY_KEY });
    void queryClient.invalidateQueries({ queryKey: MUSIC_PLAYLISTS_QUERY_KEY });
  }, [queryClient]);

  const recordTabLayout = useCallback((tab: MusicBrowseTab, event: LayoutChangeEvent) => {
    const { x, width } = event.nativeEvent.layout;
    setTabLayouts((prev) => {
      const existing = prev[tab];
      if (existing?.x === x && existing?.width === width) return prev;
      return { ...prev, [tab]: { x, width } };
    });
  }, []);

  const recordUploadLayout = useCallback((tab: MusicUploadTab, event: LayoutChangeEvent) => {
    const { x, width } = event.nativeEvent.layout;
    setUploadLayouts((prev) => {
      const existing = prev[tab];
      if (existing?.x === x && existing?.width === width) return prev;
      return { ...prev, [tab]: { x, width } };
    });
  }, []);

  const commitPagerIndex = useCallback((index: number) => {
    const next: MusicBrowseTab = index === 0 ? "recommendations" : "myMusic";
    setActiveTab((current) => (current === next ? current : next));
  }, []);

  const {
    scrollX,
    pageWidth,
    tabProgress,
    pagerPan,
    onBodyLayout,
    settleToIndex,
    pagerTargetRef,
  } = useTabPager({
    pageCount: 2,
    enabled: !hasSearch && !searchChromeOpen,
    initialIndex: browseTabIndex(activeTab),
    onTouchBegin: () => {
      bumpSearchDismiss();
      reportTouch(true);
    },
    onTouchEnd: () => reportTouch(false),
    onPagerStart: () => {
      pagerGenRef.current = reportPager(true);
    },
    onMotionEnd: () => {
      reportPager(false, pagerGenRef.current);
    },
    onCommitIndex: commitPagerIndex,
  });

  const switchTab = useCallback(
    (next: MusicBrowseTab) => {
      const index = browseTabIndex(next);
      if (index === pagerTargetRef.current) return;
      bumpSearchDismiss();
      settleToIndex(index);
    },
    [bumpSearchDismiss, pagerTargetRef, settleToIndex],
  );

  const selectUploadTab = useCallback(
    (next: MusicUploadTab) => {
      if (next === uploadTab) return;
      setUploadTab(next);
      const index = uploadTabIndex(next);
      runOnUI((target: number) => {
        "worklet";
        cancelAnimation(uploadTabProgress);
        settleEnergetic(uploadTabProgress, target, 1, 1, 0, ENERGETIC_OPEN_MS, ENERGETIC_OPEN_EASING);
      })(index);
    },
    [uploadTab, uploadTabProgress],
  );

  const handleUploaded = () => {
    refreshMusic();
    setSearch("");
    setAddTrackOpen(false);
    switchTab("myMusic");
  };

  return (
    <View style={styles.root}>
      <TabScreenHeader
        title="Музыка"
        placeholder="Поиск по музыке"
        value={search}
        onChangeText={setSearch}
        dismissKey={`${activeTab}:${searchDismissEpoch}`}
        holdSearchFocusRef={holdSearchFocusRef}
        createAction={{
          accessibilityLabel: "Добавить трек",
          onPress: () => setAddTrackOpen(true),
        }}
        searchTags={SEARCH_SUGGESTION_TAGS.music}
        searchTagId={searchTagId}
        onSearchTagIdChange={setSearchTagId}
        onSearchActiveChange={setSearchChromeOpen}
        onChipPanBegin={chipStripBusy.onChipPanBegin}
        onChipPanFinalize={chipStripBusy.onChipPanFinalize}
        onChipPanDecayEnd={chipStripBusy.onChipPanDecayEnd}
        idle={({ stripOffset }) => (
          <View style={styles.tabs}>
            <SyncPagerTabIndicator
              scrollX={scrollX}
              pageWidth={pageWidth}
              start={tabLayouts.recommendations}
              end={tabLayouts.myMusic}
              insetX={FLORA_TAB_STRIP_PAD_X()}
              stripOffset={stripOffset}
            />
            <GesturePressable
              accessibilityRole="tab"
              accessibilityState={{ selected: activeTab === "recommendations" }}
              style={floraTabChrome.tabButton}
              onLayout={(event) => recordTabLayout("recommendations", event)}
              onPress={() => switchTab("recommendations")}
            >
              <FloraTabLabel index={0} label="Рекомендации" progress={tabProgress} />
            </GesturePressable>
            <GesturePressable
              accessibilityRole="tab"
              accessibilityState={{ selected: activeTab === "myMusic" }}
              style={floraTabChrome.tabButton}
              onLayout={(event) => recordTabLayout("myMusic", event)}
              onPress={() => switchTab("myMusic")}
            >
              <FloraTabLabel index={1} label="Моя музыка" progress={tabProgress} />
            </GesturePressable>
          </View>
        )}
      />

      <View style={[styles.body, { paddingBottom: listPaddingBottom }]} onLayout={onBodyLayout}>
        <View style={styles.pagerHost} pointerEvents={hasSearch ? "none" : "auto"}>
          {loading ? (
            <View style={styles.loading}>
              <ActivityIndicator color={floraColors.greenLight} />
              <Text style={styles.emptyHint}>Загрузка музыки…</Text>
            </View>
          ) : (
            <TabPagerTrack pageCount={2} pageWidth={pageWidth} pagerPan={pagerPan} scrollX={scrollX}>
              <MusicPane
                tab="recommendations"
                pageWidth={pageWidth}
                tracks={tracks}
                playlists={playlists}
                refreshing={refreshing}
                onRefresh={refreshMusic}
                overScrollMode={hasSearch || activeTab !== "recommendations" ? "never" : "auto"}
              />
              <MusicPane
                tab="myMusic"
                pageWidth={pageWidth}
                tracks={tracks}
                playlists={playlists}
                refreshing={refreshing}
                onRefresh={refreshMusic}
                overScrollMode={hasSearch || activeTab !== "myMusic" ? "never" : "auto"}
              />
            </TabPagerTrack>
          )}
        </View>
        {hasSearch ? (
          <View style={styles.searchOverlay}>
            <MusicSearchResults query={search} onScrollBeginDrag={bumpSearchDismiss} />
          </View>
        ) : null}
      </View>

      <Modal
        visible={addTrackOpen}
        animationType="slide"
        presentationStyle="pageSheet"
        onRequestClose={() => setAddTrackOpen(false)}
      >
        <View style={[styles.modalRoot, { paddingTop: insets.top + floraSpacing.grid }]}>
          <View style={styles.modalHeader}>
            <Pressable
              accessibilityRole="button"
              accessibilityLabel="Закрыть"
              style={({ pressed }) => [styles.modalClose, pressed && styles.pressed]}
              onPress={() => setAddTrackOpen(false)}
            >
              <Ionicons name="close" size={sp(24)} color={floraColors.gray} />
            </Pressable>
            <Text style={styles.modalTitle}>Добавить трек</Text>
            <View style={styles.modalClose} />
          </View>
          <TabIndicatorBridgeProvider>
            <View style={styles.uploadTabs}>
              <View style={styles.tabs}>
                <SyncIndexTabIndicator
                  progress={uploadTabProgress}
                  layouts={[uploadLayouts.forSelf, uploadLayouts.forPlatform]}
                />
                {MUSIC_UPLOAD_TABS.map((tab, index) => (
                  <GesturePressable
                    key={tab.id}
                    accessibilityRole="tab"
                    accessibilityState={{ selected: uploadTab === tab.id }}
                    style={floraTabChrome.tabButton}
                    onLayout={(event) => recordUploadLayout(tab.id, event)}
                    onPress={() => selectUploadTab(tab.id)}
                  >
                    <FloraTabLabel index={index} label={tab.label} progress={uploadTabProgress} />
                  </GesturePressable>
                ))}
                <BlendedSearchTabIndicator progress={uploadLineProgress} />
              </View>
            </View>
          </TabIndicatorBridgeProvider>
          <AddTrackSection uploadMode={uploadTab} onUploaded={handleUploaded} />
        </View>
      </Modal>
    </View>
  );
}

const styles = liveGridStyles(() => StyleSheet.create({
  root: {
    flex: 1,
    backgroundColor: floraColors.bg,
  },
  tabs: {
    position: "relative",
    flexDirection: "row",
    alignItems: "center",
    justifyContent: "flex-start",
    overflow: "visible",
  },
  body: {
    flex: 1,
    overflow: "hidden",
  },
  pagerHost: {
    flex: 1,
  },
  searchOverlay: {
    ...StyleSheet.absoluteFill,
    backgroundColor: floraColors.bg,
    zIndex: 1,
  },
  page: {
    flex: 1,
  },
  loading: {
    flex: 1,
    alignItems: "center",
    justifyContent: "center",
    gap: floraSpacing.grid,
  },
  emptyHint: {
    color: floraColors.gray,
    fontSize: kegl(15),
    fontWeight: "300",
    letterSpacing: tracking(0.45),
  },
  pressed: {
    opacity: 0.72,
  },
  modalRoot: {
    flex: 1,
    backgroundColor: floraColors.bg,
  },
  modalHeader: {
    flexDirection: "row",
    alignItems: "center",
    justifyContent: "space-between",
    paddingHorizontal: floraSpacing.grid,
    paddingBottom: floraSpacing.gridFine,
  },
  modalClose: {
    width: sPx(40),
    height: sPx(40),
    alignItems: "center",
    justifyContent: "center",
  },
  modalTitle: {
    color: floraColors.whiteTemplate,
    fontSize: kegl(17),
    fontWeight: "300",
    letterSpacing: tracking(0.51),
  },
  uploadTabs: {
    paddingHorizontal: floraSpacing.grid,
    paddingBottom: floraSpacing.gridFine,
  },
}));
