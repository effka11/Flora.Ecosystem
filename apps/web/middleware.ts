import type { NextRequest } from "next/server";
import { NextResponse } from "next/server";
import { isIpAllowlistAllowed } from "./lib/ip_allowlist";

export function middleware(request: NextRequest) {
  // API routes enforce the same allowlist inside `lib/flora_api_proxy.ts`.
  // Keeping them out of middleware lets Next stream the request body instead of
  // buffering it for large multipart uploads.
  if (!isIpAllowlistAllowed(request)) {
    return new NextResponse("Forbidden", { status: 403 });
  }
  return NextResponse.next();
}

export const config = {
  matcher: ["/((?!api/).*)"],
};
