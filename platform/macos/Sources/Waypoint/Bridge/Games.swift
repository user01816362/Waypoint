import Foundation

extension CoreBridge {
    func listGameInstallations() throws -> [GameInstallation] {
        let result = try request(["type": "list-game-installations"])
        guard let payload = result as? [String: Any],
              let rows = payload["installations"] as? [[String: Any]] else {
            throw CoreBridgeError.invalidResponse
        }
        return try rows.map(Self.gameInstallation(from:))
    }

    func discoverGames() throws -> GameDiscoveryResult {
        let result = try request(["type": "discover-games"])
        guard let payload = result as? [String: Any],
              let rows = payload["installations"] as? [[String: Any]],
              let total = Self.nonnegativeInt(payload["total_installations"]),
              total >= rows.count,
              payload["game_files_modified"] as? Bool == false,
              payload["modded_launch_available"] is Bool else {
            throw CoreBridgeError.invalidResponse
        }
        let discoveredCount = rows.count
        let installations = try listGameInstallations()
        return GameDiscoveryResult(
            installations: installations,
            discoveredCount: discoveredCount,
            totalInstallations: installations.count,
            providerWarningCount: (payload["provider_warnings"] as? [String])?.count ?? 0
        )
    }

    func addGameInstallation(path: String) throws -> GameInstallation {
        let result = try request(["type": "add-game-installation", "path": path])
        return try Self.gameInstallation(from: result)
    }

    func selectGameInstallation(id: String) throws {
        let result = try request(["type": "select-game-installation", "installation_id": id])
        guard let payload = result as? [String: Any],
              payload["installation_id"] as? String == id,
              payload["selected"] as? Bool == true else {
            throw CoreBridgeError.invalidResponse
        }
    }

    func removeGameInstallation(id: String) throws {
        let result = try request([
            "type": "remove-game-installation",
            "installation_id": id,
            "confirmed": true,
        ])
        guard let payload = result as? [String: Any],
              payload["installation_id"] as? String == id,
              payload["removed"] as? Bool == true,
              payload["game_files_modified"] as? Bool == false else {
            throw CoreBridgeError.invalidResponse
        }
    }

    func standardLaunchRoute(installationID: String) throws -> StandardLaunchRoute {
        let result = try request([
            "type": "get-standard-launch-uri",
            "installation_id": installationID,
        ])
        guard let payload = result as? [String: Any],
              payload["installation_id"] as? String == installationID,
              let providerProductID = payload["provider_product_id"] as? String,
              !providerProductID.isEmpty,
              providerProductID.allSatisfy(\.isNumber),
              let uriString = payload["uri"] as? String,
              let uri = URL(string: uriString),
              uriString == "steam://rungameid/\(providerProductID)",
              payload["handoff_only"] as? Bool == true,
              payload["game_process_tracked"] as? Bool == false,
              payload["modded_launch_available"] is Bool else {
            throw CoreBridgeError.invalidResponse
        }
        return StandardLaunchRoute(installationID: installationID, uri: uri)
    }

    func recordStandardLaunchHandoff(installationID: String, handedOff: Bool) throws {
        let result = try request([
            "type": "record-standard-launch-handoff",
            "installation_id": installationID,
            "handed_off": handedOff,
        ])
        guard let payload = result as? [String: Any],
              payload["recorded"] as? Bool == true else {
            throw CoreBridgeError.invalidResponse
        }
    }

    func inspectGameRuntime(installationID: String) throws -> GameRuntimeInspectionResponse {
        let result = try request([
            "type": "inspect-game-runtime",
            "installation_id": installationID,
        ])
        return try Self.parseRuntimeInspectionResponse(from: result, expectedInstallationID: installationID)
    }

    func getLaunchPlan(installationID: String) throws -> LaunchPlan {
        let result = try request([
            "type": "get-launch-plan",
            "installation_id": installationID,
        ])
        return try Self.parseLaunchPlan(from: result, expectedInstallationID: installationID)
    }

    func setInstallationLaunchOptions(
        installationID: String,
        customArgs: String,
        protonDLLOverride: String?
    ) throws -> SaveLaunchOptionsResult {
        let trimmedOverride = protonDLLOverride?.trimmingCharacters(in: .whitespacesAndNewlines)
        var command: [String: Any] = [
            "type": "set-installation-launch-options",
            "installation_id": installationID,
            "custom_args": customArgs,
        ]
        if let trimmedOverride, !trimmedOverride.isEmpty {
            command["proton_dll_override"] = trimmedOverride
        } else {
            command["proton_dll_override"] = NSNull()
        }
        let result = try request(command)
        guard let payload = result as? [String: Any],
              payload["installation_id"] as? String == installationID,
              let rawPlan = payload["launch_plan"] else {
            throw CoreBridgeError.invalidResponse
        }
        let options = try Self.parseLaunchOptions(from: payload["launch_options"])
        let plan = try Self.parseLaunchPlan(from: rawPlan, expectedInstallationID: installationID)
        return SaveLaunchOptionsResult(
            installationID: installationID,
            launchOptions: options,
            launchPlan: plan
        )
    }

    static func parseLaunchOptions(from value: Any?) throws -> InstallationLaunchOptions {
        guard let value, !(value is NSNull) else {
            return .empty
        }
        guard let object = value as? [String: Any] else {
            throw CoreBridgeError.invalidResponse
        }
        let customArgs = object["custom_args"] as? String ?? ""
        let protonDLLOverride = try Self.optionalString(object["proton_dll_override"] ?? NSNull())
        return InstallationLaunchOptions(
            customArgs: customArgs,
            protonDLLOverride: protonDLLOverride
        )
    }

    static func parseLaunchPlan(
        from value: Any,
        expectedInstallationID: String? = nil
    ) throws -> LaunchPlan {
        guard let payload = value as? [String: Any],
              let installationID = payload["installation_id"] as? String,
              !installationID.isEmpty,
              expectedInstallationID == nil || installationID == expectedInstallationID,
              let parsedEnv = payload["parsed_env"] as? [String: String],
              let parsedPrefix = payload["parsed_prefix"] as? [String],
              let parsedArgs = payload["parsed_args"] as? [String],
              let protonDetected = payload["proton_detected"] as? Bool,
              let executionEnvironment = payload["execution_environment"] as? String,
              let moddedLaunchAvailable = payload["modded_launch_available"] as? Bool,
              let notes = payload["notes"] as? [String] else {
            throw CoreBridgeError.invalidResponse
        }
        let launchOptions = try Self.parseLaunchOptions(from: payload["launch_options"])
        let suggestedDLLOverride = try Self.optionalString(payload["suggested_dll_override"] ?? NSNull())
        let effectiveDLLOverride = try Self.optionalString(payload["effective_dll_override"] ?? NSNull())
        let steamPreview = try Self.optionalString(payload["steam_launch_options_preview"] ?? NSNull())
        let standardLaunchURI = try Self.optionalString(payload["standard_launch_uri"] ?? NSNull())
        return LaunchPlan(
            installationID: installationID,
            launchOptions: launchOptions,
            parsedEnv: parsedEnv,
            parsedPrefix: parsedPrefix,
            parsedArgs: parsedArgs,
            protonDetected: protonDetected,
            suggestedDLLOverride: suggestedDLLOverride,
            effectiveDLLOverride: effectiveDLLOverride,
            executionEnvironment: executionEnvironment,
            steamLaunchOptionsPreview: steamPreview,
            standardLaunchURI: standardLaunchURI,
            moddedLaunchAvailable: moddedLaunchAvailable,
            notes: notes
        )
    }

    static func parseRuntimeInspectionResponse(
        from value: Any,
        expectedInstallationID: String? = nil
    ) throws -> GameRuntimeInspectionResponse {
        guard let payload = value as? [String: Any],
              let installationID = payload["installation_id"] as? String,
              !installationID.isEmpty,
              expectedInstallationID == nil || installationID == expectedInstallationID,
              let present = payload["present"] as? Bool,
              let rawInspection = payload["inspection"] as? [String: Any],
              let engine = rawInspection["engine"] as? String,
              let runtime = rawInspection["runtime"] as? String,
              let executionEnvironment = rawInspection["execution_environment"] as? String,
              let architectures = rawInspection["architectures"] as? [String],
              let detectedLoaders = rawInspection["detected_loaders"] as? [String],
              let evidence = rawInspection["evidence"] as? [String] else {
            throw CoreBridgeError.invalidResponse
        }
        let executableFormat = rawInspection["executable_format"] as? String
        let primaryExecutable = rawInspection["primary_executable"] as? String
        let inspection = GameRuntimeInspection(
            executableFormat: executableFormat,
            architectures: architectures,
            primaryExecutable: primaryExecutable,
            engine: engine,
            runtime: runtime,
            executionEnvironment: executionEnvironment,
            detectedLoaders: detectedLoaders,
            evidence: evidence
        )
        return GameRuntimeInspectionResponse(
            installationID: installationID,
            present: present,
            inspection: inspection
        )
    }

    private static func gameInstallation(from value: Any) throws -> GameInstallation {
        guard let row = value as? [String: Any] else {
            throw CoreBridgeError.invalidResponse
        }
        guard let rawReason = row["standard_launch_unavailable_reason"] else {
            throw CoreBridgeError.invalidResponse
        }
        let standardLaunchUnavailableReason = rawReason as? String
        guard rawReason is NSNull || standardLaunchUnavailableReason != nil else {
            throw CoreBridgeError.invalidResponse
        }
        let rawProductID = row["provider_product_id"]
        guard let rawProductID else {
            throw CoreBridgeError.invalidResponse
        }
        let providerProductID = rawProductID as? String
        guard rawProductID is NSNull || providerProductID.map({ !$0.isEmpty && $0.count <= 256 }) == true else {
            throw CoreBridgeError.invalidResponse
        }
        guard let rawProviderBuildID = row["provider_build_id"] else {
            throw CoreBridgeError.invalidResponse
        }
        let providerBuildID = rawProviderBuildID as? String
        guard rawProviderBuildID is NSNull || providerBuildID.map({
            !$0.isEmpty
                && $0.utf8.count <= 256
                && !$0.unicodeScalars.contains(where: CharacterSet.controlCharacters.contains)
        }) == true else {
            throw CoreBridgeError.invalidResponse
        }
        let identityStatus = row["identity_status"] as? String
        let validUnavailableReason = standardLaunchUnavailableReason.map {
            ["installation-missing", "launcher-route-unavailable", "multiple-steam-installations"]
                .contains($0)
        } ?? true
        let expectedEvidence: Set<String> = [
            "provider-product-id",
            "provider-display-name",
            "user-selected-folder",
            "game-adapter-match",
        ]
        guard let rawGameID = row["game_id"] else {
            throw CoreBridgeError.invalidResponse
        }
        let gameID = rawGameID as? String
        guard rawGameID is NSNull || gameID.map(Self.isValidGameID) == true else {
            throw CoreBridgeError.invalidResponse
        }
        guard
              let id = row["id"] as? String,
              let displayName = row["display_name"] as? String,
              let path = row["path"] as? String,
              let source = row["source"] as? String,
              let identityStatus,
              let evidence = row["identity_evidence"] as? [String],
              let isSelected = row["is_selected"] as? Bool,
              let present = row["present"] as? Bool,
              let standardLaunchAvailable = row["standard_launch_available"] as? Bool,
              let moddedLaunchAvailable = row["modded_launch_available"] as? Bool,
              let compatibilityStatus = row["compatibility_status"] as? String,
              Self.isValidSourceID(source),
              NSString(string: path).isAbsolutePath,
              !id.isEmpty,
              !displayName.isEmpty,
              !path.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
              ["provider-reported", "game-validated", "unidentified"].contains(identityStatus),
              !evidence.isEmpty,
              evidence.allSatisfy(expectedEvidence.contains),
              Set(evidence).count == evidence.count,
              ["runtime-verified", "build-verified", "source-reviewed", "unsupported", "unverified"].contains(compatibilityStatus),
              standardLaunchAvailable == (standardLaunchUnavailableReason == nil),
              validUnavailableReason,
              Self.validIdentity(
                source: source,
                identityStatus: identityStatus,
                gameID: gameID,
                productID: providerProductID,
                buildID: providerBuildID,
                evidence: evidence
              ),
              providerBuildID == nil || source != "manual",
              !isSelected || present,
              present || standardLaunchUnavailableReason == "installation-missing",
              !present || source != "manual" || standardLaunchUnavailableReason == "launcher-route-unavailable",
              !present || source != "steam" || standardLaunchAvailable
                || standardLaunchUnavailableReason == "multiple-steam-installations",
              !standardLaunchAvailable || (present && source == "steam" && providerProductID != nil) else {
            throw CoreBridgeError.invalidResponse
        }
        let launchOptions = try Self.parseLaunchOptions(from: row["launch_options"])
        return GameInstallation(
            id: id,
            gameID: gameID,
            displayName: displayName,
            path: path,
            source: source,
            providerProductID: providerProductID,
            providerBuildID: providerBuildID,
            identityStatus: identityStatus,
            identityEvidence: evidence,
            launchOptions: launchOptions,
            isSelected: isSelected,
            present: present,
            standardLaunchAvailable: standardLaunchAvailable,
            standardLaunchUnavailableReason: standardLaunchUnavailableReason,
            moddedLaunchAvailable: moddedLaunchAvailable,
            compatibilityStatus: compatibilityStatus
        )
    }

    private static func isValidGameID(_ value: String) -> Bool {
        guard let first = value.utf8.first else { return false }
        return value.utf8.count <= 80
            && ((97...122).contains(first) || (48...57).contains(first))
            && value.utf8.allSatisfy { (97...122).contains($0) || (48...57).contains($0) || [45, 46, 95].contains($0) }
    }

    private static func isValidSourceID(_ value: String) -> Bool {
        guard let first = value.utf8.first else { return false }
        return value.utf8.count <= 64
            && ((97...122).contains(first) || (48...57).contains(first))
            && value.utf8.allSatisfy { (97...122).contains($0) || (48...57).contains($0) || [45, 46, 95].contains($0) }
    }

    private static func validIdentity(
        source: String,
        identityStatus: String,
        gameID: String?,
        productID: String?,
        buildID: String?,
        evidence: [String]
    ) -> Bool {
        let actual = Set(evidence)
        let providerEvidence: Set<String> = ["provider-product-id", "provider-display-name"]
        let manualEvidence: Set<String> = ["user-selected-folder"]
        let adapterEvidence: Set<String> = ["game-adapter-match"]
        if source == "manual" {
            switch identityStatus {
            case "unidentified":
                return gameID == nil && productID == nil && buildID == nil && actual == manualEvidence
            case "game-validated":
                return gameID != nil && productID == nil && buildID == nil && actual == manualEvidence.union(adapterEvidence)
            default:
                return false
            }
        }
        let validProductID = productID.map {
            !$0.isEmpty && $0.utf8.count <= 256
                && $0.utf8.allSatisfy { (48...57).contains($0) || (65...90).contains($0) || (97...122).contains($0) || [45, 46, 95].contains($0) }
        } == true
        let numericProductID = productID.map { !$0.isEmpty && $0.utf8.allSatisfy { (48...57).contains($0) } } == true
        guard validProductID, source != "steam" || numericProductID else { return false }
        switch identityStatus {
        case "provider-reported":
            return gameID == nil && actual == providerEvidence
        case "game-validated":
            return gameID != nil && actual == providerEvidence.union(adapterEvidence)
        default:
            return false
        }
    }
}
