interface AeraLogoProps {
  size?: number;
  className?: string;
}

/**
 * Minimalist geometric "A" monogram for AERA.
 * Designed to stay razor-sharp at any scale in both AERA Glass and Monochrome Noir.
 */
export default function AeraLogo({ size = 24, className = "" }: AeraLogoProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 32 32"
      fill="none"
      xmlns="http://www.w3.org/2000/svg"
      className={className}
      aria-label="AERA"
    >
      {/* Left & right geometric A-legs meeting at a sharp apex */}
      <path
        d="M16 4.5L5.75 26.5H10.2L16 13.75L21.8 26.5H26.25L16 4.5Z"
        fill="currentColor"
      />
      {/* Subtle floating crossbar / inner chevron */}
      <path
        d="M12.35 21.4H19.65L18.45 24.15H13.55L12.35 21.4Z"
        fill="currentColor"
        fillOpacity="0.72"
      />
    </svg>
  );
}
