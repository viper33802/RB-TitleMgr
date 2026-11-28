/** Small "i" marker whose hover tooltip carries explanatory text, so screens stay uncluttered. */
export default function HelpTip({ text }: { text: string }) {
  return (
    <span className="help-tip" title={text} aria-label={text} role="img">
      ⓘ
    </span>
  );
}
