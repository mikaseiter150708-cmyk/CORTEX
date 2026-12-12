// ESLint per spec/01 §4.6: strict type-checked rules, hooks as errors, a11y strict.
import tseslint from 'typescript-eslint'
import reactHooks from 'eslint-plugin-react-hooks'
import jsxA11y from 'eslint-plugin-jsx-a11y'

export default tseslint.config(
  { ignores: ['dist', 'node_modules', 'src-tauri', 'coverage', '*.config.js', '*.config.ts'] },
  ...tseslint.configs.strictTypeChecked,
  {
    files: ['src/**/*.{ts,tsx}'],
    languageOptions: { parserOptions: { projectService: true, tsconfigRootDir: import.meta.dirname } },
    plugins: { 'react-hooks': reactHooks, 'jsx-a11y': jsxA11y },
    rules: {
      ...reactHooks.configs.recommended.rules,
      'react-hooks/exhaustive-deps': 'error',
      ...jsxA11y.flatConfigs.strict.rules,
      'no-console': 'error',
      'no-restricted-syntax': [
        'error',
        {
          selector: 'Literal[value=/^#[0-9a-fA-F]{3,8}$/]',
          message: 'Colours come from src/design/tokens.css or palettes.ts.',
        },
      ],
    },
  },
  {
    // the palette values, the colour arithmetic and the tests that check them against the spec
    files: ['src/design/palettes.ts', 'src/design/colour.ts', 'src/design/*.test.ts'],
    rules: { 'no-restricted-syntax': 'off' },
  },
)
