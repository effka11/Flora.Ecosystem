import type { ReactNode } from "react";
import { MusicRoutePanelLayout } from "@/app/(dashboard)/music/music_route_panel_layout";
import { floraPageMetadata } from "@/lib/flora_document_title";

export const metadata = floraPageMetadata("Музыка");

export default function MusicLayout({ children }: { children: ReactNode }) {
  return <MusicRoutePanelLayout>{children}</MusicRoutePanelLayout>;
}
