// "Choose image..." for a title's poster: a file input in both builds (desktop and browser), so the
// image's bytes are sent to the app wherever it runs.
import { useRef } from "react";
import { api, posterFromFile, type PosterSource } from "../api";

export default function PosterButton({
  label,
  onPicked,
  onError,
}: {
  label: string;
  /** The chosen image and its preview (data URL). */
  onPicked: (poster: PosterSource, preview: string) => void;
  onError: (msg: string) => void;
}) {
  const input = useRef<HTMLInputElement>(null);
  const picked = async (f: File | undefined) => {
    if (!f) return;
    try {
      const poster = await posterFromFile(f);
      onPicked(poster, await api.posterPreview(poster));
    } catch (e) {
      onError(String(e));
    } finally {
      if (input.current) input.current.value = ""; // choosing the same file again still fires
    }
  };
  return (
    <>
      <button onClick={() => input.current?.click()}>{label}</button>
      <input
        ref={input}
        type="file"
        accept=".jpg,.jpeg,.png,.webp,.gif,.bmp,image/jpeg,image/png,image/webp,image/gif,image/bmp"
        style={{ display: "none" }}
        onChange={(e) => picked(e.target.files?.[0])}
      />
    </>
  );
}
