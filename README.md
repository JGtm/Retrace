# Retrace

Le chemin parcouru dans GTA VI (mode histoire), dessiné sur la carte du jeu et relu à la demande, comme le
« Hero's Path » de Zelda.

![Aperçu de la barre de lecture](docs/apercu.png)

*Aperçu dessiné hors du jeu, avec une police de remplacement. En jeu, la police est celle de GTA VI.*

## Utilisation

Ouvrir la carte. Le trajet n'est jamais affiché tant qu'on ne le demande pas.

| Bouton (manette, ou clavier) | Effet |
|---|---|
| Y (Triangle), ou T | Affiche le trajet entier, puis lit ou met en pause ; une fois la lecture finie, le masque |
| Maintenir pendant la lecture | Avance rapide : quatre fois plus vite, jusqu'à ce qu'on relâche |
| Maintenir le reste du temps | Masque le trajet |

Le chemin de Jason est bleu clair, celui de Lucia est pêche, tous deux bordés de sombre comme les icônes de la carte. Pendant
la lecture, un petit personnage refait le chemin, avec la silhouette et la couleur de celui qui était joué :
ce qui reste à parcourir est vif, ce qui est déjà refait est transparent. Une route reprise plus tard reste vive jusqu'au
dernier passage.
Une téléportation montre des anneaux au départ et à l'arrivée ; une mort est en rouge avec une croix.
Quand on change de personnage, l'un s'efface et l'autre apparaît, sans anneaux.

## Les deux parties

| Dossier | Fichier installé | Rôle |
|---|---|---|
| `enregistreur/` | `mods\Retrace.asi` (ViceHook) | Écrit le chemin dans `mods\Retrace.trk` toutes les 10 secondes, et à chaque coupure |
| `carte/` | `plugins\RetraceMap.asi` (VISE) | Dessine et anime ce chemin sur la carte |
| `commun/` | | Code partagé : appels au jeu, lecture des réglages |
| `verif/` | | Test de chargement de l'enregistreur, à lancer avant une installation |
| `menu/` | | Options à ajouter au menu Paramètres > Mods et à `ReglagesMods.ini` |

## Prérequis

- GTA VI 1.0.2.1 avec VODKA. Sur une autre version du jeu, rien n'est tracé.
- ViceHook 0.9.0 pour l'enregistreur, VISE 0.9.5 ou plus récent pour la carte.
- Une manette Xbox ou compatible. Une manette PlayStation doit être présentée comme une manette Xbox (Steam, DS4Windows).
- Pour compiler : Rust (cible `x86_64-pc-windows-msvc`) et les Build Tools C++ de Visual Studio.

## Compiler et installer

```powershell
cargo test --release
cargo build --release
```

Puis, jeu fermé :

1. Copier `target\release\retrace.dll` dans `mods` sous le nom `Retrace.asi`.
2. Copier `target\release\RetraceMap.dll` dans `plugins` sous le nom `RetraceMap.asi`.
3. Ajouter le contenu de `menu\ReglagesMods-retrace.ini` à `mods\ReglagesMods.ini`.
4. Pour les options dans le menu du jeu, ajouter `menu\NativeSettings-retrace.xml` à `mods\NativeSettings.xml`.
5. Dans `vise.ini`, ajouter `overlay_init_delay_ms = 0`. Sans cette ligne, VISE prépare les lettres du jeu avant son module de
   dessin et l'aide s'affiche avec la police de VISE. Si le jeu se bloque au lancement, la retirer.

Journaux : lignes `[Retrace]` de `mods\ViceHook.log` et `[RetraceMap]` de `vise.log`.

## Options

Les réglages gardent leur premier nom, `trajet_`, pour ne pas perdre les choix déjà faits.

| Réglage | Valeur de départ | Effet |
|---|---|---|
| `trajet_actif` | 1 | 0 arrête l'enregistrement |
| `trajet_trace` | 1 | 0 : jamais sur la carte |
| `trajet_personnage_joue` | 0 | 0 : Jason et Lucia, dans l'ordre du temps ; 1 : seulement le personnage joué |
| `trajet_animation` | 0 | 1 : la lecture démarre dès l'affichage |
| `trajet_vitesse` | 0 | Combien de fois plus vite que dans le jeu ; 0 fait tenir tout le trajet en 45 secondes au plus |
| `trajet_tolerance_pied`, `trajet_tolerance_vehicule` | 1 et 2,5 | Écart maximal entre la ligne et le chemin réel, en mètres |

## Comment ça marche

- **Un point quand le chemin tourne, pas quand le temps passe.** Une ligne droite à 300 km/h donne un point tous les
  250 m, une épingle en donne beaucoup. Une heure simulée : 1 253 points, 14 Ko, écart maximal de 2,5 m.
- **Coupures.** Un voyage rapide, un chargement, un changement de personnage ou une mort coupe la ligne. Un saut brusque
  aussi : plus de 15 m à pied (porte, cinématique) ou de 50 m en véhicule.
- **Croisements.** Toutes les bordures sont dessinées avant tous les traits : un croisement reste net. Le trait transparent
  n'est dessiné qu'une fois à chaque endroit, sinon il foncerait là où le chemin se croise ou se répète.
  Au-delà de 20 000 formes par image, la bordure n'est plus dessinée, pour garder le jeu fluide.
- **Format** : décrit en tête de `enregistreur/src/track.rs`. 32 octets d'en-tête, puis 14 octets par point.
- **Calage sur la carte** : chaque point est posé à son altitude réelle, avec deux images du jeu de retard. Le cadrage
  est lu dans la mémoire du jeu.
- **Style du jeu** : VISE tire la police et les boutons des fichiers du jeu. S'il n'y arrive pas, sa propre police les remplace.

## Limites connues

- Un seul fichier, quelle que soit la sauvegarde chargée.
- Les points enregistrés avant la version 0.5.0 ne disent pas qui était joué : ils sont en bleu, et restent affichés avec
  « Personnage joué ».
- Après le rechargement d'une sauvegarde, le chemin fait depuis cette sauvegarde reste affiché.
- Un saut de moins de 15 m à pied, ou de 50 m en véhicule, est relié par un trait droit.
- Un taxi et un déplacement de mission se voient comme une téléportation.
- Les points enregistrés avant la version 0.2.0 n'ont pas d'altitude : ils prennent celle du point connu le plus proche.
- `trajet_carte = 1` pose des points roses sur la carte : c'est un ancien essai, coupé par défaut.

## Droits

Licence MIT. Le calcul du cadrage vient de Leonida-Map-Tracker, et les mesures de l'interface du jeu viennent de VISE :
voir `LICENCES-TIERCES.md`. Aucun fichier du jeu n'est dans ce dépôt.
