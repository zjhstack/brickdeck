/** @type {import('tailwindcss').Config} */
export default {
  content: ['./index.html', './src/**/*.{ts,tsx}'],
  theme: {
    extend: {
      colors: {
        ink: { 900: '#0B0F1A', 800: '#111827', 700: '#1B2437' },
        cyanx: '#22D3EE',
        purplex: '#A78BFA',
      },
    },
  },
  plugins: [],
};
