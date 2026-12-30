"use client";

import Link from "next/link";
import { usePathname } from "next/navigation";
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
} from "react";
import { GridOverlay } from "./grid_overlay";
import { GOV_NAV_ITEMS } from "./gov_navigation";
import styles from "./gov_shell.module.css";
import { useViewportFrameCssVars } from "./viewport_frame";

type TabIndicatorStyle = CSSProperties & {
  "--gov-tab-indicator-left": string;
  "--gov-tab-indicator-width": string;
};

export type GovShellProps = {
  children: ReactNode;
  statusSlot?: ReactNode;
};

function FloraLogoMark() {
  return (
    <span className={styles.logoMark} aria-hidden>
      <svg viewBox="-1 -1 514 514" fill="currentColor">
        <path d="M 53.5,-0.5 C 56.5,-0.5 59.5,-0.5 62.5,-0.5C 98.1954,8.78801 131.195,23.9547 161.5,45C 187.279,65.3598 204.446,91.5265 213,123.5C 215.724,134.786 218.057,146.119 220,157.5C 248.224,185.954 271.558,217.954 290,253.5C 295.805,237.67 298.472,221.337 298,204.5C 255.63,165.358 241.963,117.692 257,61.5C 261.267,43.6981 266.934,26.3648 274,9.5C 276.995,6.73524 280.495,5.90191 284.5,7C 311.11,37.0534 328.61,71.8868 337,111.5C 339.901,143.561 332.901,173.227 316,200.5C 315.495,225.862 310.328,250.196 300.5,273.5C 318.276,313.262 331.109,354.595 339,397.5C 354.297,381.077 366.464,362.577 375.5,342C 366.155,321.12 360.321,299.287 358,276.5C 355.653,246.235 361.987,217.902 377,191.5C 392.393,163.443 411.559,138.276 434.5,116C 439.437,114.631 443.604,115.797 447,119.5C 462.712,165.275 466.379,211.942 458,259.5C 445.726,297.367 423.226,327.7 390.5,350.5C 379.089,375.995 363.256,398.328 343,417.5C 345.43,441.076 346.93,464.742 347.5,488.5C 347.333,494.833 347.167,501.167 347,507.5C 346.31,509.35 345.144,510.684 343.5,511.5C 340.833,511.5 338.167,511.5 335.5,511.5C 334.164,509.99 332.997,508.323 332,506.5C 331.737,491.132 330.904,475.799 329.5,460.5C 283.056,485.948 236.723,485.781 190.5,460C 178.992,453.749 167.992,446.749 157.5,439C 150.322,433.483 143.489,427.649 137,421.5C 135.902,417.495 136.735,413.995 139.5,411C 173.858,397.128 209.524,391.128 246.5,393C 278.478,397.571 305.312,411.738 327,435.5C 324.008,403.209 317.675,371.542 308,340.5C 285.698,341.035 263.865,337.701 242.5,330.5C 186.861,343.228 140.028,328.561 102,286.5C 88.2905,271.411 76.2905,255.077 66,237.5C 64.2762,232.269 65.7762,228.435 70.5,226C 107.758,223.175 143.758,228.508 178.5,242C 209.464,257.462 231.131,281.295 243.5,313.5C 256.211,317.761 269.211,320.928 282.5,323C 289.167,323.667 295.833,323.667 302.5,323C 286.514,277.177 263.68,235.343 234,197.5C 226.569,188.066 218.402,179.232 209.5,171C 177.329,168.39 147.996,158.056 121.5,140C 105.463,127.298 92.2965,112.132 82,94.5C 66.3798,67.3052 54.8798,38.4718 47.5,8C 48.4182,4.30485 50.4182,1.47151 53.5,-0.5 Z" />
      </svg>
    </span>
  );
}

function isGovTabActive(pathname: string, href: string) {
  return pathname === href || pathname.startsWith(`${href}/`);
}

function GovNavTabs() {
  const pathname = usePathname();
  const rowRef = useRef<HTMLDivElement>(null);
  const tabRefs = useRef<(HTMLAnchorElement | null)[]>([]);
  const motionPrimedRef = useRef(false);
  const [motionEnabled, setMotionEnabled] = useState(false);
  const [indicator, setIndicator] = useState({ left: 0, width: 0 });

  const activeIndex = GOV_NAV_ITEMS.findIndex((item) => isGovTabActive(pathname, item.href));

  const syncIndicator = useCallback(() => {
    const target = activeIndex >= 0 ? tabRefs.current[activeIndex] : null;
    if (!target) {
      setIndicator({ left: 0, width: 0 });
      return;
    }
    const width = target.offsetWidth;
    if (width <= 0) return;
    setIndicator({ left: target.offsetLeft, width });
  }, [activeIndex]);

  useLayoutEffect(() => {
    syncIndicator();
  }, [syncIndicator]);

  useEffect(() => {
    syncIndicator();
    const row = rowRef.current;
    const observer = typeof ResizeObserver !== "undefined" ? new ResizeObserver(syncIndicator) : null;
    if (observer) {
      if (row) observer.observe(row);
      for (const el of tabRefs.current) {
        if (el) observer.observe(el);
      }
    }
    window.addEventListener("resize", syncIndicator);
    void document.fonts?.ready.then(syncIndicator);
    return () => {
      window.removeEventListener("resize", syncIndicator);
      observer?.disconnect();
    };
  }, [syncIndicator]);

  useEffect(() => {
    if (motionPrimedRef.current || indicator.width <= 0) return;
    motionPrimedRef.current = true;
    const frame = requestAnimationFrame(() => setMotionEnabled(true));
    return () => cancelAnimationFrame(frame);
  }, [indicator.width]);

  const indicatorStyle: TabIndicatorStyle = {
    "--gov-tab-indicator-left": `${indicator.left}px`,
    "--gov-tab-indicator-width": `${indicator.width}px`,
  };

  return (
    <nav className={styles.nav} aria-label="Разделы">
      <div className={styles.navTabsWrap}>
        <div ref={rowRef} className={styles.navTabs}>
          {GOV_NAV_ITEMS.map((item, index) => {
            const active = index === activeIndex;
            return (
              <Link
                key={item.href}
                href={item.href}
                ref={(node) => {
                  tabRefs.current[index] = node;
                }}
                className={`${styles.navLink} ${active ? styles.navLinkActive : ""}`}
                aria-current={active ? "page" : undefined}
              >
                <span className={styles.navLinkLabel}>{item.label}</span>
              </Link>
            );
          })}
          <div
            className={`${styles.navIndicator} ${motionEnabled ? "" : styles.navIndicatorStatic}`}
            style={indicatorStyle}
            aria-hidden
          />
        </div>
      </div>
    </nav>
  );
}

function GovShellInner({ children, statusSlot }: GovShellProps) {
  useViewportFrameCssVars(true);

  return (
    <div className={styles.page}>
      <GridOverlay />

      <header className={styles.header}>
        <div className={styles.headerInner}>
          <Link href="/overview" className={styles.logo} aria-label="Flora Gov">
            <FloraLogoMark />
            <span className={styles.logoText}>FLORA</span>
            <span className={styles.logoSuffix}>GOV</span>
          </Link>
          {statusSlot ? <div className={styles.status}>{statusSlot}</div> : null}
        </div>
        <GovNavTabs />
      </header>

      <main className={styles.main}>{children}</main>
    </div>
  );
}

export function GovShell(props: GovShellProps) {
  return <GovShellInner {...props} />;
}
