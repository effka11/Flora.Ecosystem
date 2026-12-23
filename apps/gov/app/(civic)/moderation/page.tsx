import type { Metadata } from "next";
import { CIVIC_NAV, civicPageMetadata } from "../civic_nav";
import { ModerationPanel } from "./moderation_panel";

const nav = CIVIC_NAV.moderation;

export const metadata: Metadata = civicPageMetadata(nav);

export default function ModerationPage() {
  return <ModerationPanel />;
}
