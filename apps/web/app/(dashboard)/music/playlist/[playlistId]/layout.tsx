import type { ReactNode } from "react";
import { floraPageMetadata } from "@/lib/flora_document_title";

export const metadata = floraPageMetadata("Плейлист");

export default function MusicPlaylistLayout({ children }: { children: ReactNode }) {
  return children;
}
