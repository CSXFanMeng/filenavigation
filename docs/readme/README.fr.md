# FileNavigation

[Toutes les langues](../../README.md) · [Dernière version](https://github.com/CSXFanMeng/filenavigation/releases/latest)

FileNavigation est une application de bureau Rust + Tauri permettant de rechercher des fichiers et dossiers dans un répertoire local sélectionné. La recherche reste entièrement sur l’ordinateur ; aucun nom, chemin ou contenu n’est envoyé.

## Fonctionnalités

- Journaux locaux rotatifs INFO/WARN/ERROR avec codes source, traces et visionneuse dans les paramètres ([DIAGNOSTICS.md](../DIAGNOSTICS.md))
- Inspection des fichiers utilisés, détails des programmes et libération après confirmation et vérification d’identité
- Recherche locale de fichiers et dossiers
- Glissez un dossier local dans la fenêtre pour lancer immédiatement la recherche avec les règles actuelles
- Vérification locale SHA-256/SHA-512 d’un fichier, d’un dossier entier ou des résultats filtrés, avec empreinte globale comparable
- Nettoyage des doublons dans un dossier, le dossier de recherche actuel ou les résultats filtrés, avec confirmation SHA-256, une copie protégée par groupe et récupération via la corbeille
- Correspondance littérale ou par expression régulière des noms avec gestion de la casse
- Backend Rust/Tauri entièrement asynchrone avec annulation et progression en direct
- Filtrage, tri et rendu progressif des résultats
- Arborescence relative à plusieurs niveaux avec dossiers repliés par défaut, dossiers prioritaires et tailles cumulées
- Parcours de toutes les entrées visibles sans mot-clé ni limite de résultats
- Interface moderne et adaptative avec icônes Lucide et focus accessible
- Fenêtre sans bordure dessinée par l’application avec commandes localisées
- Espace de travail fixe et liste de résultats défilant indépendamment
- Interface en 20 langues stockées dans des fichiers séparés
- Fenêtre de mise à jour dans la barre de titre avec notes GitHub localisées et défilantes et installation automatique signée
- Fenêtre de paramètres avec thèmes clair et sombre persistants
- Affichage des empreintes des installateurs pour vérifier leur intégrité

## Téléchargements

- Windows : `.exe` et `.msi`
- macOS : `.dmg` et `.app`
- Linux : `.deb`, `.rpm` et `.AppImage`

Téléchargez les paquets depuis [GitHub Releases](https://github.com/CSXFanMeng/filenavigation/releases/latest).

## Développement Et Compilation

```bash
npm install
npm run tauri:dev
npm run tauri:build
```

Sous PowerShell, utilisez `npm.cmd` si `npm.ps1` est bloqué. Les paquets sont générés dans `src-tauri/target/release/bundle/`.

## Langues Et Mises À Jour

Les traductions sont dans `src/i18n/locales`. [RELEASE_NOTES.md](../../RELEASE_NOTES.md) utilise des blocs `<!-- lang:xx -->`. Le vérificateur choisit la langue active, puis l’anglais, puis le texte complet de la Release.

## Construit Avec OpenAI Codex Et GPT-5.6

OpenAI Codex et GPT-5.6 ont servi de collaborateurs d'ingénierie pour l'architecture, la recherche asynchrone annulable, l'internationalisation modulaire, le débogage de l'interface adaptative et sans bordure, l'automatisation multiplateforme de la CI et des versions, la documentation multilingue ainsi que la vérification continue par compilation et tests.

L'IA est utilisée uniquement pendant le développement. FileNavigation n'appelle aucun service OpenAI à l'exécution et n'envoie à aucun modèle les noms de fichiers, chemins, recherches ou contenus de fichiers.

## Licence

Le projet utilise la [FileNavigation Non-Commercial Source License](../../LICENSE.md). L’usage commercial, la revente, l’hébergement SaaS, les services payants, l’intégration commerciale fermée et l’inclusion dans un produit commercial sont interdits.
